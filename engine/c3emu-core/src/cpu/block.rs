//! Execution engine: decoded-block cache and the run loop.
//!
//! A block is the straight-line code from an address up to the first instruction
//! that changes the flow (branch, write to pc, SWI, coprocessor access), the end of
//! the 4 KB page, or the next address with a code hook. It is decoded once into a list
//! of operations (handler + instruction word) and cached by virtual address, checked
//! against the current translation (physical address) and a per-page generation.
//!
//! Self-modifying code: blocks mark the physical lines they cover. After a page
//! is first invalidated, a bounded halfword bitmap refines its coarse line mask.
//! A store that overlaps an active code region bumps that page's generation and
//! ends the current block after the storing instruction. So executing a block gives
//! exactly what executing its instructions one by one from memory would.

use std::cell::Cell;

use super::{uc_error, Cpu, Ex, R, PAGE_BITS};

/// An operation: the handler for one instruction and its encoding.
pub(super) type OpFn = for<'a, 'c> fn(&'c mut Cpu<'a>, u32) -> R<()>;

#[derive(Clone, Copy)]
pub(super) struct Op {
    f: OpFn,
    raw: u32,
}

pub(super) struct Block {
    va: u32,
    pa: u32,
    thumb: bool,
    generation: u32,
    epoch: u32,
    /// The first address has code hooks.
    hooked: bool,
    ops: Box<[Op]>,
    /// The block that followed last time: (its address, Cpu::world then, block).
    succ: Cell<(u32, u64, *const Block)>,
}

pub(super) const BLOCKS: usize = 1 << 16;
/// Decoded blocks kept before the whole cache is dropped and rebuilt.
const ARENA_MAX: usize = 1 << 18;
const MAX_OPS: usize = 64;
/// Code lines (256 bytes) for self-modifying-code detection.
pub(super) const LINE_BITS: u32 = 8;

// At most 1 MiB of halfword bitmaps (plus hash-table overhead). Old
// immutable ROM and most data pages never need more than the coarse bitmap.
const PRECISE_PAGES: usize = 4096;
#[derive(Default)]
pub(super) struct CodeCoverage([u64;32]);

impl CodeCoverage {
    // ARM/Thumb opcodes are halfword aligned. Cover both bytes of every
    // halfword touched by a byte/halfword/word or wider host/DMA write.
    fn visit(start: usize, len: usize, mut visit: impl FnMut(usize, u64) -> bool) -> bool {
        debug_assert!(len > 0 && start+len <= 4096);
        let first = start >> 1;
        let last = (start + len - 1) >> 1;
        for word in (first >> 6)..=(last >> 6) {
            let low = if word == first >> 6 { first & 63 } else { 0 };
            let high = if word == last >> 6 { last & 63 } else { 63 };
            let mask = (u64::MAX << low) & (u64::MAX >> (63 - high));
            if visit(word, mask) { return true; }
        }
        false
    }
    fn overlaps(&self, start: usize, len: usize) -> bool {
        Self::visit(start,len,|word,mask| self.0[word] & mask != 0)
    }
    fn mark(&mut self, start: usize, len: usize) {
        if len != 0 {
            Self::visit(start,len,|word,mask| { self.0[word] |= mask; false });
        }
    }
}

#[inline(always)]
fn slot(va: u32) -> usize {
    ((va >> 1) ^ (va >> 15)) as usize & (BLOCKS - 1)
}

impl<'a> Cpu<'a> {
    /// True if any byte of a wholly contained physical range might replace code.
    /// This must use the same coarse/precise checks as each original store.
    #[inline]
    pub(super) fn code_range_overlaps(&self, pa: u32, n: usize) -> bool {
        debug_assert!(n > 0 && (pa as usize & 4095) + n <= 4096);
        let page = pa >> PAGE_BITS;
        let start = pa as usize & 4095;
        let first = start >> LINE_BITS;
        let last = (start + n - 1) >> LINE_BITS;
        let mask = ((1u64 << (last - first + 1)) - 1) << (first + ((page as usize & 3) * 16));
        self.code_lines[(page >> 2) as usize] & mask != 0
            && self.code_coverage.get(&page).is_none_or(|coverage| coverage.overlaps(start, n))
    }

    /// Test the actual store; invalidate and end block only if code is touched.
    #[inline]
    pub(super) fn smc_check_range(&mut self, pa: u32, n: usize) {
        if self.code_range_overlaps(pa, n) {
            self.smc(pa);
        }
    }

    #[cold]
    fn smc(&mut self, pa: u32) {
        let page = (pa >> PAGE_BITS) as usize;
        self.page_gen[page] = self.page_gen[page].wrapping_add(1);
        // A new generation invalidates *all* blocks on the page. It is therefore
        // safe to start recording precise coverage here, not mid-generation.
        // Preserve the original conservative line behavior if the budget fills.
        if let Some(bits) = self.code_coverage.get_mut(&(page as u32)) {
            *bits = CodeCoverage::default();
        } else if self.code_coverage.len() < PRECISE_PAGES {
            self.code_coverage.insert(page as u32, CodeCoverage::default());
        }
        // the 16 lines of the page are 16 bits of one word
        let first = page << (PAGE_BITS - LINE_BITS);
        self.code_lines[first >> 6] &= !(0xFFFFu64 << (first & 63));
        self.brk = true; // leave the (possibly stale) current block
        self.world += 1;
        self.stat_smc += 1;
    }

    /// Forget every decoded block (hooks changed).
    pub(super) fn flush_blocks(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.world += 1;
    }

    #[inline(always)]
    fn valid(&self, b: &Block) -> bool {
        b.thumb == self.thumb && b.epoch == self.epoch && b.generation == self.page_gen[(b.pa >> PAGE_BITS) as usize]
    }

    /// The block at pc (decoding it if needed), `prev` the block that ran before (its
    /// successor link is tried first and updated). Err: prefetch abort / unmapped.
    /// Blocks live in the arena until it is dropped as a whole (here, and only when
    /// no block is running), so the pointers stay valid meanwhile.
    fn block(&mut self, prev: &mut *const Block) -> R<*const Block> {
        let va = self.pc;
        if !prev.is_null() {
            // nothing that could invalidate the link happened since (TLB flush, code
            // overwritten, hooks changed): the address alone identifies the block
            let (sva, world, sb) = unsafe { (**prev).succ.get() };
            if sva == va && world == self.world && unsafe { (*sb).thumb } == self.thumb {
                self.stat_chained += 1;
                return Ok(sb);
            }
        }
        let pa = self.fetch_pa(va)?;
        let s = slot(va);
        let mut b = self.blocks[s];
        if b.is_null() || unsafe { (*b).va != va || (*b).pa != pa } || !self.valid(unsafe { &*b }) {
            self.stat_decodes += 1;
            if self.arena.len() >= ARENA_MAX {
                self.blocks.fill(std::ptr::null());
                self.arena.clear();
                *prev = std::ptr::null();
            }
            let nb = Box::new(self.decode_block(va, pa));
            b = &*nb as *const Block;
            self.arena.push(nb);
            self.blocks[s] = b;
        }
        if !prev.is_null() {
            unsafe { (**prev).succ.set((va, self.world, b)) };
        }
        Ok(b)
    }

    fn decode_block(&mut self, va: u32, pa: u32) -> Block {
        let thumb = self.thumb;
        let w = if thumb { 2 } else { 4 };
        let page = pa & !0xFFF;
        let ptr = self.page_ptr(page);
        let mut ops = Vec::with_capacity(16);
        let mut off = pa & 0xFFF;
        let first_va = va;
        while (off as usize) + w as usize <= 4096 && ops.len() < MAX_OPS {
            let a = first_va.wrapping_add(off - (pa & 0xFFF));
            if !ops.is_empty() && self.has_addr_hook(a) {
                break; // hooked addresses start their own block
            }
            let raw = unsafe {
                if thumb {
                    u16::from_le((ptr.add(off as usize) as *const u16).read_unaligned()) as u32
                } else {
                    u32::from_le((ptr.add(off as usize) as *const u32).read_unaligned())
                }
            };
            let (f, ends): (OpFn, bool) = if thumb {
                (super::thumb::decode(raw as u16), super::thumb::ends_block(raw as u16))
            } else {
                (super::arm::decode(raw), super::arm::ends_block(raw))
            };
            ops.push(Op { f, raw });
            off += w;
            if ends {
                break;
            }
        }
        // from now on stores to this page take the slow path (with the SMC check)
        let p = (pa >> PAGE_BITS) as usize;
        if self.code_page[p] == 0 {
            self.code_page[p] = 1;
            for (e, f) in self.tlb.iter_mut().zip(self.tlbf.iter_mut()) {
                if e.pa == page && e.vpn != u32::MAX {
                    e.wtag = u32::MAX;
                    f.wtag = u32::MAX;
                }
            }
        }
        if let Some(bits) = self.code_coverage.get_mut(&(p as u32)) {
            bits.mark((pa & 4095) as usize, (off - (pa & 4095)) as usize);
        }
        // mark the code lines
        let (lo, hi) = (pa >> LINE_BITS, (page + off - 1) >> LINE_BITS);
        for line in lo..=hi {
            let l = line as usize;
            self.code_lines[l >> 6] |= 1 << (l & 63);
        }
        Block {
            va,
            pa,
            thumb,
            generation: self.page_gen[(pa >> PAGE_BITS) as usize],
            epoch: self.epoch,
            hooked: self.has_addr_hook(va),
            ops: ops.into_boxed_slice(),
            succ: Cell::new((0, u64::MAX, std::ptr::null())),
        }
    }

    /// Run from `begin` (bit 0 = Thumb) until `until`, `timeout` microseconds (0 = no
    /// limit), `count` instructions (0 = no limit), WFI, or emu_stop.
    pub fn emu_start(&mut self, begin: u64, until: u64, timeout: u64, count: usize) -> Result<(), uc_error> {
        self.stop = false;
        self.err = None;
        self.wfi = false;
        self.thumb = begin & 1 != 0;
        self.pc = begin as u32 & !1;
        let deadline = (timeout > 0).then(|| crate::clock::Instant::now() + std::time::Duration::from_micros(timeout));
        let limit = if count > 0 { self.insn_limit.min(self.icount + count as u64) } else { self.insn_limit };
        let mut next_time_check = self.icount + 0x4000;
        let mut first = true;
        let until = until as u32 & !1;
        let trace_all = !self.all_code_hooks.is_empty();
        let mut prev: *const Block = std::ptr::null();
        'run: loop {
            if self.stop || self.pc == until || self.icount >= limit {
                break;
            }
            if let Some(d) = deadline {
                if self.icount >= next_time_check {
                    next_time_check = self.icount + 0x4000;
                    if crate::clock::Instant::now() >= d {
                        break;
                    }
                }
            }
            let blk = match self.block(&mut prev) {
                // SAFETY: the arena is only dropped by self.block(), not while a block runs
                Ok(b) => {
                    prev = b;
                    unsafe { &*b }
                }
                Err(e) => {
                    if self.exception(e) {
                        break;
                    }
                    first = false;
                    continue;
                }
            };
            self.stat_blocks += 1;
            let pc0 = self.pc;
            let w = if blk.thumb { 2 } else { 4 };
            if !self.block_hooks.is_empty() {
                let hs = self.block_hooks.clone();
                self.jumped = false;
                let size = blk.ops.len() as u32 * w;
                for h in hs {
                    (h.borrow_mut())(self, pc0 as u64, size);
                }
                if self.stop {
                    break;
                }
                if self.pc != pc0 || self.jumped {
                    self.jumped = false;
                    first = false;
                    continue;
                }
            }
            if !first && (blk.hooked || trace_all) && self.code_hooks(pc0, w) {
                if self.stop {
                    break;
                }
                self.jumped = false;
                continue;
            }
            first = false;
            self.jumped = false;
            self.brk = false;
            let mut pc = pc0;
            let room = (limit - self.icount).min(blk.ops.len() as u64) as usize;
            for (n, op) in blk.ops[..room].iter().enumerate() {
                if n > 0 && trace_all {
                    if self.code_hooks(pc, w) {
                        if self.stop {
                            break 'run;
                        }
                        self.jumped = false;
                        continue 'run;
                    }
                }
                self.pc = pc;
                let r = (op.f)(self, op.raw);
                self.icount += 1;
                if let Err(e) = r {
                    self.jumped = false;
                    self.brk = false;
                    if self.exception(e) {
                        break 'run;
                    }
                    continue 'run;
                }
                if self.jumped | self.brk {
                    self.pc = if self.jumped { self.next } else { pc.wrapping_add(w) };
                    self.jumped = false;
                    self.brk = false;
                    continue 'run;
                }
                pc = pc.wrapping_add(w);
            }
            self.pc = pc;
        }
        match self.err.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// An instruction did not complete normally (pc = that instruction). Returns true
    /// if the run must end.
    fn exception(&mut self, e: Ex) -> bool {
        match e {
            Ex::Wfi => {
                self.pc = self.pc.wrapping_add(4); // mcr: ARM
                self.wfi = true;
                true
            }
            Ex::Swi => {
                self.pc = self.pc.wrapping_add(if self.thumb { 2 } else { 4 });
                self.intr(2);
                false
            }
            Ex::Bkpt => {
                self.intr(7);
                false
            }
            Ex::DataAbort => {
                self.intr(4);
                false
            }
            Ex::PrefetchAbort => {
                self.intr(3);
                false
            }
            Ex::Undef => {
                let hs = self.invalid_hooks.clone();
                for h in hs {
                    if (h.borrow_mut())(self) {
                        return false;
                    }
                }
                self.err = Some(uc_error::INSN_INVALID);
                true
            }
            Ex::Err(e) => {
                self.err = Some(e);
                true
            }
        }
    }
}

#[cfg(test)]
mod coverage_tests {
    use super::{CodeCoverage, Cpu};
    use crate::cpu::{Prot, RegisterARM as Reg};
    const BASE: u32 = 0x1000_0000;

    #[test]
    fn marker_matches_byte_reference_at_halfword_word_and_page_edges() {
        let mut bits = CodeCoverage::default();
        let mut marked = [false; 4096];
        for (a, n) in [(0,2),(126,6),(248,14),(2042,64),(4094,2)] {
            bits.mark(a,n);
            marked[a..a+n].fill(true);
        }
        for a in 0..4096 {
            for n in [1,2,3,4,7,32,127,256,1024,4096-a] {
                if a+n <= 4096 {
                    assert_eq!(bits.overlaps(a,n), marked[a..a+n].iter().any(|&v|v), "{a} {n}");
                }
            }
        }
    }

    fn setup() -> Cpu<'static> {
        let mut c=Cpu::new();
        c.mem_map(BASE as u64,0x2000,Prot::ALL).unwrap();c
    }
    fn thumb(c:&mut Cpu, pc:u32, until:u32)->u64 {
        c.reg_write(Reg::R0,0).unwrap(); c.emu_start(pc as u64|1,until as u64,0,20).unwrap();
        c.reg_read(Reg::R0).unwrap()
    }
    fn words(h:&[u16])->Vec<u8>{h.iter().flat_map(|v|v.to_le_bytes()).collect()}
    #[test]
    fn neighboring_data_does_not_redecode_but_partial_code_writes_do() {
        let mut c=setup(); let pc=BASE+0x100;
        c.mem_write(pc as u64,&words(&[0x2001,0xe7fe])).unwrap();
        assert_eq!(thumb(&mut c,pc,pc+2),1);
        c.mem_write((pc+0x30)as u64,&[1]).unwrap(); // first coarse invalidation enables precision
        assert_eq!(thumb(&mut c,pc,pc+2),1);
        let generation=c.stat_smc;let dec=c.stat_decodes;
        c.mem_write((pc+0x30)as u64,&[2,3,4,5]).unwrap();
        assert_eq!(thumb(&mut c,pc,pc+2),1);
        assert_eq!((c.stat_smc,c.stat_decodes),(generation,dec));
        // Starts in a different coarse line, changes only the low byte of the opcode.
        c.mem_write((pc-3)as u64,&[0,0,0,9]).unwrap();
        assert_eq!(thumb(&mut c,pc,pc+2),9);
        assert_eq!(c.stat_smc,generation+1);
    }
    #[test]
    fn a_guest_store_to_next_thumb_instruction_breaks_running_block() {
        let mut c=setup();let pc=BASE+0x80;
        c.mem_write(pc as u64,&words(&[0x800a,0x2001,0xe7fe])).unwrap(); // STRH r2,[r1]; MOVS r0,#1; b .
        c.reg_write(Reg::R1,(pc+0x20)as u64).unwrap(); c.reg_write(Reg::R2,0x2009).unwrap();
        assert_eq!(thumb(&mut c,pc,pc+4),1);
        assert_eq!(thumb(&mut c,pc,pc+4),1); // precision active
        c.reg_write(Reg::R1,(pc+2)as u64).unwrap();
        assert_eq!(thumb(&mut c,pc,pc+4),9);
    }
    #[test]
    fn cross_page_host_and_arm_guest_stores_invalidate_real_code() {
        let mut c=setup();let pc=BASE+4096;
        let arm=|a:&[u32]|a.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<u8>>();
        c.mem_write(pc as u64,&arm(&[0xe3a0_0001,0xeaff_fffe])).unwrap(); // MOV r0,#1; b .
        let run=|c:&mut Cpu|{c.emu_start(pc as u64,(pc+4)as u64,0,16).unwrap();c.reg_read(Reg::R0).unwrap()};
        assert_eq!(run(&mut c),1);
        c.mem_write((pc+16)as u64,&[7]).unwrap(); assert_eq!(run(&mut c),1);
        let generation=c.stat_smc;
        c.mem_write((pc-1)as u64,&[0,4]).unwrap();
        assert_eq!(run(&mut c),4);assert_eq!(c.stat_smc,generation+1);
        let helper=BASE+0x200;
        c.mem_write(helper as u64,&arm(&[0xe581_2000,0xeaff_fffe])).unwrap(); // STR r2,[r1]; b .
        c.reg_write(Reg::R1,pc as u64).unwrap();c.reg_write(Reg::R2,0xe3a0_0006).unwrap();
        c.emu_start(helper as u64,(helper+4)as u64,0,16).unwrap();
        assert_eq!(run(&mut c),6);
    }
}

#[cfg(test)]
mod independent_smc_tests {
    use super::{CodeCoverage,Cpu,PRECISE_PAGES};
    use crate::cpu::{Prot,RegisterARM as Reg,uc_error};
    const PA:u32=0x1000_0000;

    fn c() -> Cpu<'static>{
        let mut c=Cpu::new();
        c.mem_map(PA as u64,0x4000,Prot::ALL).unwrap();
        c
    }
    fn thumb_mov(c:&mut Cpu,pa:u32,value:u8){
        c.mem_write(pa as u64,&[value,0x20,0xfe,0xe7]).unwrap();
    }
    fn run(c:&mut Cpu,va:u32,thumb:bool)->u64{
        c.reg_write(Reg::R0,0).unwrap();
        c.emu_start((va|thumb as u32)as u64,(va+16)as u64,0,1).unwrap();
        c.reg_read(Reg::R0).unwrap()
    }

    #[test]
    fn mmu_alias_with_existing_store_tlb_invalidate_both_virtual_code_variants(){
        let mut c=c();
        let (ttbr,l2a,l2b)=(0x1100_0000u32,0x1100_4000u32,0x1100_4400u32);
        c.mem_map(ttbr as u64,0x5000,Prot::ALL).unwrap();
        let va=0x2000_0080u32;let vb=0x3000_1080u32;let pc=PA+0x80;
        for (v,l2) in [(va,l2a),(vb,l2b)]{
            c.mem_write((ttbr+4*(v>>20))as u64,&(l2|1).to_le_bytes()).unwrap();
            c.mem_write((l2+4*((v>>12)&255))as u64,&(PA|0xff2).to_le_bytes()).unwrap();
        }
        thumb_mov(&mut c,pc,1);
        c.ttbr=ttbr;c.dacr=3;c.sctlr|=1;
        c.flush_tlb();
        // Pre-fill writable, fast aliases before decoding their shared physical page.
        assert!(c.st8(vb+0x40,0).is_ok());assert!(c.st8(va+0x40,0).is_ok());
        assert_eq!(run(&mut c,va,true),1);
        assert_eq!(run(&mut c,vb,true),1);
        assert!(c.st8(vb,2).is_ok()); // must invalidate both even via pre-existing alias
        assert_eq!(run(&mut c,va,true),2);
        assert_eq!(run(&mut c,vb,true),2);
        let saved=c.stat_decodes;
        assert!(c.st8(vb+0x40,1).is_ok());
        assert_eq!(run(&mut c,va,true),2);assert_eq!(run(&mut c,vb,true),2);
        assert_eq!(c.stat_decodes,saved);
        assert!(c.st8(va,3).is_ok());
        assert_eq!(run(&mut c,va,true),3);assert_eq!(run(&mut c,vb,true),3);
    }

    #[test]
    fn exact_arm_coverage_includes_both_halfwords_and_wide_host_writes(){
        let mut c=c();let pc=PA+0x100;
        c.mem_write(pc as u64,&[1,0,0xa0,0xe3,0xfe,0xff,0xff,0xea]).unwrap(); // mov r0,#1
        assert_eq!(run(&mut c,pc,false),1);
        c.mem_write((pc+0x40)as u64,&[0]).unwrap();
        assert_eq!(run(&mut c,pc,false),1);
        // Change only high halfword: MOV r0,#1 -> MVN r0,#1.
        c.mem_write((pc+2)as u64,&[0xe0]).unwrap();
        assert_eq!(run(&mut c,pc,false),0xffff_fffe);
        // A broad host/DMA write touching only its last word's first byte.
        let mut data=vec![0u8;257];data[256]=7;
        c.mem_write((pc-256)as u64,&data).unwrap();
        assert_eq!(run(&mut c,pc,false),0xffff_fff8);
    }

    #[test]
    fn cross_page_guest_store_unaligned_overlaps_both_and_updates_both(){
        let mut c=c();let pa=PA+0xffe;let pb=PA+0x1000;
        c.mem_write(pa as u64,&[1,0x20,2,0x20,0xfe,0xe7]).unwrap();
        assert_eq!(run(&mut c,pa,true),1);assert_eq!(run(&mut c,pb,true),2);
        c.mem_write(pa as u64,&[1,0x20,2,0x20]).unwrap();
        assert_eq!(run(&mut c,pa,true),1);assert_eq!(run(&mut c,pb,true),2);
        assert!(c.st32(pa,0x2004_2003).is_ok());
        assert_eq!(run(&mut c,pa,true),3);assert_eq!(run(&mut c,pb,true),4);
        // Last byte of first instruction plus first half of second, unaligned cross page.
        assert!(c.st16(pa+1,0x0520).is_ok());
        assert_eq!(run(&mut c,pa,true),3);assert_eq!(run(&mut c,pb,true),5);
    }

    #[test]
    fn coverage_budget_falls_back_to_coarse_invalidation(){
        let mut c=c();let pc=PA+0x80;
        for p in 0..PRECISE_PAGES as u32 {
            c.code_coverage.insert(p,CodeCoverage::default());
        }
        thumb_mov(&mut c,pc,1);assert_eq!(run(&mut c,pc,true),1);
        let old=c.stat_smc;
        c.mem_write((pc+0x40)as u64,&[0]).unwrap();assert_eq!(run(&mut c,pc,true),1);
        assert_eq!(c.stat_smc,old+1);
        assert_eq!(c.code_coverage.len(),PRECISE_PAGES);
        assert!(c.st8(pc,2).is_ok());assert_eq!(run(&mut c,pc,true),2);
    }

    #[test]
    fn distinct_blocks_same_page_and_hook_epoch_do_not_lose_coverage(){
        let mut c=c();let a=PA+0x10;let b=PA+0x80;
        thumb_mov(&mut c,a,1);thumb_mov(&mut c,b,2);
        assert_eq!(run(&mut c,a,true),1);assert_eq!(run(&mut c,b,true),2);
        c.mem_write((a+8)as u64,&[1]).unwrap();
        assert_eq!(run(&mut c,a,true),1);assert_eq!(run(&mut c,b,true),2);
        // Epoch change invalidates both; retaining stale coverage can over-invalidate only.
        c.flush_blocks();
        assert!(c.st8(b,3).is_ok());assert_eq!(run(&mut c,b,true),3);
        assert_eq!(run(&mut c,a,true),1);
        assert!(c.st8(a,4).is_ok());assert_eq!(run(&mut c,a,true),4);
        assert_eq!(run(&mut c,b,true),3);
    }

    #[test]
    fn mmio_overlay_then_ram_redecodes_on_guest_code_write(){
        let mut c=c();let p=PA+0x1000;
        thumb_mov(&mut c,p,1);assert_eq!(run(&mut c,p,true),1);
        assert!(c.st8(p,2).is_ok());assert_eq!(run(&mut c,p,true),2);
        c.mmio_map(p as u64,0x1000,None::<fn(&mut Cpu,u64,usize)->u64>,Some(|_:&mut Cpu,_addr,_size,_v|{})).unwrap();
        c.mem_write(p as u64,&[3]).unwrap(); // API intentionally does not write RAM
        c.mem_map(p as u64,0x1000,Prot::ALL).unwrap();
        assert_eq!(run(&mut c,p,true),2);
        assert!(c.st8(p,4).is_ok());assert_eq!(run(&mut c,p,true),4);
    }

    #[test]
    fn mmio_callback_dma_updates_the_next_cached_instruction(){
        use std::cell::Cell;
        use std::rc::Rc;
        let mut c=c();let pc=PA+0x80;let mmio=0x4000_0000u32;
        // STR r2,[r1]; MOVS r0,#1; b .
        c.mem_write(pc as u64,&[0x0a,0x60,1,0x20,0xfe,0xe7]).unwrap();
        let dma_addr=Rc::new(Cell::new(pc+0x40));
        let cb_addr=dma_addr.clone();
        c.mmio_map(mmio as u64,0x1000,None::<fn(&mut Cpu,u64,usize)->u64>,
            Some(move |c:&mut Cpu,_off,_size,v:u64|{
                c.mem_write(cb_addr.get() as u64,&(v as u16).to_le_bytes()).unwrap();
            })).unwrap();
        c.reg_write(Reg::R1,mmio as u64).unwrap();
        c.reg_write(Reg::R2,0x2009).unwrap();
        let run2=|c:&mut Cpu|{
            c.emu_start((pc|1)as u64,(pc+16)as u64,0,2).unwrap();
            c.reg_read(Reg::R0).unwrap()
        };
        assert_eq!(run2(&mut c),1); // first coarse invalidation
        assert_eq!(run2(&mut c),1); // exact coverage established
        dma_addr.set(pc+2);
        assert_eq!(run2(&mut c),9); // real code write breaks the active block
    }

    #[test]
    fn thumb_bl_prefix_suffix_on_distinct_pages_track_separately(){
        let mut c=c();let pc=PA+0xffe;
        c.mem_write(pc as u64,&[0,0xf0,1,0xf8,0,0x20,0,0x20,0xfe,0xe7]).unwrap();
        let run2=|c:&mut Cpu|{
            c.emu_start((pc|1)as u64,(pc+20)as u64,0,2).unwrap();
            c.reg_read(Reg::PC).unwrap()
        };
        assert_eq!(run2(&mut c),(pc+6)as u64);
        c.mem_write((pc+2)as u64,&[1]).unwrap();
        assert_eq!(run2(&mut c),(pc+6)as u64);
        c.mem_write((pc+2)as u64,&[2]).unwrap();
        assert_eq!(run2(&mut c),(pc+8)as u64);
    }

    #[test]
    fn physical_top_address_range_checks_without_wrap(){
        let mut c=c();
        c.mem_map(0xfffff000,0x1000,Prot::ALL).unwrap();
        c.mem_write(0xffffffff,&[0x12]).unwrap();
        assert_eq!(c.mem_read_as_vec(0xffffffff,1).unwrap(),[0x12]);
        assert_eq!(c.mem_write(0xfffffffe,&[0x11,0x22,0x33]),Err(uc_error::WRITE_UNMAPPED));
        assert_eq!(c.mem_read_as_vec(0xfffffffe,2).unwrap(),[0x11,0x22]);
    }
}
