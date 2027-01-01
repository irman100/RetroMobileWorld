//! ARM (32-bit) instruction set, ARMv5TE.

use super::block::OpFn;
use super::{Cpu, Ex, R};

#[inline(always)]
fn add_with_carry(a: u32, b: u32, cin: bool) -> (u32, bool, bool) {
    let r64 = a as u64 + b as u64 + cin as u64;
    let r = r64 as u32;
    (r, r64 >> 32 != 0, (!(a ^ b) & (a ^ r)) >> 31 != 0)
}

#[inline(always)]
fn sat_add(a: i32, b: i32) -> (u32, bool) {
    match a.checked_add(b) {
        Some(r) => (r as u32, false),
        None => (if a < 0 { i32::MIN } else { i32::MAX } as u32, true),
    }
}

#[inline(always)]
fn sat_sub(a: i32, b: i32) -> (u32, bool) {
    match a.checked_sub(b) {
        Some(r) => (r as u32, false),
        None => (if a < 0 { i32::MIN } else { i32::MAX } as u32, true),
    }
}

/// Shift by an immediate amount (operand 2 / addressing): (value, carry out).
#[inline(always)]
pub(super) fn shift_imm(v: u32, ty: u32, amt: u32, c: bool) -> (u32, bool) {
    match ty {
        0 => {
            if amt == 0 { (v, c) } else { (v << amt, (v >> (32 - amt)) & 1 != 0) }
        }
        1 => {
            if amt == 0 { (0, v >> 31 != 0) } else { (v >> amt, (v >> (amt - 1)) & 1 != 0) }
        }
        2 => {
            if amt == 0 {
                (((v as i32) >> 31) as u32, v >> 31 != 0)
            } else {
                (((v as i32) >> amt) as u32, (v >> (amt - 1)) & 1 != 0)
            }
        }
        _ => {
            if amt == 0 {
                (((c as u32) << 31) | (v >> 1), v & 1 != 0) // RRX
            } else {
                (v.rotate_right(amt), (v >> (amt - 1)) & 1 != 0)
            }
        }
    }
}

/// Shift by a register amount (bottom byte).
#[inline(always)]
pub(super) fn shift_reg(v: u32, ty: u32, amt: u32, c: bool) -> (u32, bool) {
    let amt = amt & 0xFF;
    if amt == 0 {
        return (v, c);
    }
    match ty {
        0 => match amt {
            1..=31 => (v << amt, (v >> (32 - amt)) & 1 != 0),
            32 => (0, v & 1 != 0),
            _ => (0, false),
        },
        1 => match amt {
            1..=31 => (v >> amt, (v >> (amt - 1)) & 1 != 0),
            32 => (0, v >> 31 != 0),
            _ => (0, false),
        },
        2 => {
            if amt >= 32 {
                (((v as i32) >> 31) as u32, v >> 31 != 0)
            } else {
                (((v as i32) >> amt) as u32, (v >> (amt - 1)) & 1 != 0)
            }
        }
        _ => {
            let r = amt & 31;
            if r == 0 { (v, v >> 31 != 0) } else { (v.rotate_right(r), (v >> (r - 1)) & 1 != 0) }
        }
    }
}

/// Does this ARM instruction end a translation block (changes the flow)?
pub(super) fn ends_block(i: u32) -> bool {
    let op = (i >> 25) & 7;
    let rd15 = (i >> 12) & 0xF == 15;
    i >> 28 == 0xF
        || op == 5 && (i >> 28 == 0xE || i & (1 << 24) != 0) // B (not conditional: side exit), BL
        || i & 0x0FFF_FFD0 == 0x012F_FF10 // BX / BLX reg
        || (op <= 1 && rd15 && (i >> 21) & 0xC != 0x8) // ALU writing pc
        || (op == 2 || op == 3) && i & (1 << 20) != 0 && rd15
        || op == 4 && i & (1 << 20) != 0 && i & 0x8000 != 0
        || op == 7
}

/// Condition check at the top of an ARM handler.
macro_rules! cond {
    ($c:ident, $i:ident) => {
        if $i >> 28 != 0xE && !$c.cond($i >> 28) {
            return Ok(());
        }
    };
}

/// The handler for ARM instruction `i`.
pub(super) fn decode(i: u32) -> OpFn {
    if i >> 28 == 0xF {
        return a_uncond;
    }
    match (i >> 25) & 7 {
        0 => {
            if i & 0x90 == 0x90 {
                a_mul_extra
            } else if i & 0x0190_0000 == 0x0100_0000 {
                a_misc
            } else if i & 0x10 != 0 {
                a_dp_regshift
            } else {
                a_dp_reg
            }
        }
        1 => {
            if i & 0x0190_0000 == 0x0100_0000 {
                if i & 0x0020_0000 != 0 { a_msr_imm } else { a_undef }
            } else {
                a_dp_imm
            }
        }
        2 => a_ldst_imm,
        3 => {
            if i & 0x10 != 0 { a_undef } else { a_ldst_reg }
        }
        4 => a_ldm_stm,
        5 => {
            if i & (1 << 24) != 0 { a_bl } else { a_b }
        }
        6 => a_undef, // LDC/STC/MCRR/MRRC: no such coprocessor
        _ => {
            if i & (1 << 24) != 0 {
                a_swi
            } else if i & 0x10 == 0 {
                a_undef // CDP
            } else {
                a_mcr_mrc
            }
        }
    }
}

fn a_uncond(c: &mut Cpu<'_>, i: u32) -> R<()> {
    c.arm_uncond(i)
}

fn a_mul_extra(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    c.arm_mul_or_extra(i)
}

fn a_misc(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    c.arm_misc(i)
}

fn a_dp_regshift(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    let rs = c.regs[((i >> 8) & 0xF) as usize];
    let rm = (i & 0xF) as usize;
    let v = if rm == 15 { c.pc.wrapping_add(12) } else { c.regs[rm] };
    let (op2, sc) = shift_reg(v, (i >> 5) & 3, rs, c.flag_c());
    c.data_proc(i, op2, sc, (i >> 16) & 0xF == 15)
}

fn a_dp_reg(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    let (op2, sc) = shift_imm(c.r((i & 0xF) as usize), (i >> 5) & 3, (i >> 7) & 31, c.flag_c());
    c.data_proc(i, op2, sc, false)
}

fn a_dp_imm(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    let rot = ((i >> 8) & 0xF) * 2;
    let v = (i & 0xFF).rotate_right(rot);
    let sc = if rot == 0 { c.flag_c() } else { v >> 31 != 0 };
    c.data_proc(i, v, sc, false)
}

fn a_msr_imm(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    c.arm_msr(i, (i & 0xFF).rotate_right(((i >> 8) & 0xF) * 2))
}

fn a_undef(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    Err(Ex::Undef)
}

fn a_ldst_imm(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    c.arm_ldr_str(i, i & 0xFFF)
}

fn a_ldst_reg(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    let (off, _) = shift_imm(c.r((i & 0xF) as usize), (i >> 5) & 3, (i >> 7) & 31, c.flag_c());
    c.arm_ldr_str(i, off)
}

fn a_ldm_stm(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    c.arm_ldm_stm(i)
}

fn a_b(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    let off = ((i << 8) as i32 >> 6) as u32;
    c.jump(c.pc.wrapping_add(8).wrapping_add(off));
    Ok(())
}

fn a_bl(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    let off = ((i << 8) as i32 >> 6) as u32;
    c.regs[14] = c.pc.wrapping_add(4);
    c.jump(c.pc.wrapping_add(8).wrapping_add(off));
    Ok(())
}

fn a_swi(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    Err(Ex::Swi)
}

fn a_mcr_mrc(c: &mut Cpu<'_>, i: u32) -> R<()> {
    cond!(c, i);
    c.arm_mcr_mrc(i)
}

impl<'a> Cpu<'a> {
    pub(super) fn arm_uncond(&mut self, i: u32) -> R<()> {
        if i & 0x0E00_0000 == 0x0A00_0000 {
            // BLX imm
            let off = ((i << 8) as i32 >> 6) as u32 | ((i >> 23) & 2);
            self.regs[14] = self.pc.wrapping_add(4);
            let t = self.pc.wrapping_add(8).wrapping_add(off);
            self.thumb = true;
            self.jump(t);
            return Ok(());
        }
        if i & 0x0D70_F000 == 0x0550_F000 {
            return Ok(()); // PLD
        }
        Err(Ex::Undef)
    }

    pub(super) fn data_proc(&mut self, i: u32, op2: u32, sc: bool, rn_plus12: bool) -> R<()> {
        let op = (i >> 21) & 0xF;
        let s = i & (1 << 20) != 0;
        let rn = ((i >> 16) & 0xF) as usize;
        let rd = ((i >> 12) & 0xF) as usize;
        let a = if rn_plus12 { self.pc.wrapping_add(12) } else { self.r(rn) };
        let c = self.flag_c();
        let (res, write) = match op {
            0x0 | 0x8 => (a & op2, op == 0),
            0x1 | 0x9 => (a ^ op2, op == 1),
            0xC => (a | op2, true),
            0xD => (op2, true),
            0xE => (a & !op2, true),
            0xF => (!op2, true),
            _ => {
                let (r, cf, v) = match op {
                    0x2 | 0xA => add_with_carry(a, !op2, true),
                    0x3 => add_with_carry(op2, !a, true),
                    0x4 | 0xB => add_with_carry(a, op2, false),
                    0x5 => add_with_carry(a, op2, c),
                    0x6 => add_with_carry(a, !op2, c),
                    _ => add_with_carry(op2, !a, c), // RSC
                };
                let write = !matches!(op, 0xA | 0xB);
                if s && !(rd == 15 && write) {
                    self.set_nzcv(r, cf, v);
                }
                if write {
                    self.write_dp(rd, r, s);
                }
                return Ok(());
            }
        };
        if s && !(rd == 15 && write) {
            self.set_nzc(res, sc);
        }
        if write {
            self.write_dp(rd, res, s);
        }
        Ok(())
    }

    /// Result of a data-processing instruction; `movs pc, ...` returns from exceptions.
    #[inline(always)]
    fn write_dp(&mut self, rd: usize, v: u32, s: bool) {
        if rd == 15 && s {
            let spsr = self.spsr();
            self.set_cpsr(spsr);
            self.jump(v);
        } else {
            self.w(rd, v);
        }
    }

    pub(super) fn arm_misc(&mut self, i: u32) -> R<()> {
        let op = (i >> 4) & 0xF;
        let rd = ((i >> 12) & 0xF) as usize;
        let rm = (i & 0xF) as usize;
        match op {
            0 => {
                if i & 0x0020_0000 != 0 {
                    let v = self.r(rm);
                    return self.arm_msr(i, v);
                }
                // MRS
                let v = if i & (1 << 22) != 0 { self.spsr() } else { self.cpsr_full() };
                self.w(rd, v);
                Ok(())
            }
            1 => match (i >> 21) & 3 {
                1 => {
                    self.bx(self.r(rm)); // BX
                    Ok(())
                }
                3 => {
                    let z = self.r(rm).leading_zeros(); // CLZ
                    self.w(rd, z);
                    Ok(())
                }
                _ => Err(Ex::Undef),
            },
            2 if (i >> 21) & 3 == 1 => {
                self.bx(self.r(rm)); // BXJ: no Jazelle, plain BX
                Ok(())
            }
            3 if (i >> 21) & 3 == 1 => {
                let t = self.r(rm);
                self.regs[14] = self.pc.wrapping_add(4); // BLX reg
                self.bx(t);
                Ok(())
            }
            5 => {
                // QADD / QSUB / QDADD / QDSUB
                let rn = ((i >> 16) & 0xF) as usize;
                let (a, b) = (self.r(rm) as i32, self.r(rn) as i32);
                let (b, q0) = if i & (1 << 22) != 0 { sat_add(b, b) } else { (b as u32, false) };
                let (r, q) = if i & (1 << 21) != 0 { sat_sub(a, b as i32) } else { sat_add(a, b as i32) };
                if q || q0 {
                    self.set_q();
                }
                self.w(rd, r);
                Ok(())
            }
            7 if (i >> 21) & 3 == 1 => Err(Ex::Bkpt),
            8 | 0xA | 0xC | 0xE => self.arm_dsp_mul(i),
            _ => Err(Ex::Undef),
        }
    }

    /// SMLAxy / SMLAWy / SMULWy / SMLALxy / SMULxy.
    fn arm_dsp_mul(&mut self, i: u32) -> R<()> {
        let rd = ((i >> 16) & 0xF) as usize;
        let rn = ((i >> 12) & 0xF) as usize;
        let rs = ((i >> 8) & 0xF) as usize;
        let rm = (i & 0xF) as usize;
        let x = i & (1 << 5) != 0;
        let y = i & (1 << 6) != 0;
        let half = |v: u32, top: bool| -> i32 { if top { (v as i32) >> 16 } else { v as i16 as i32 } };
        let (m, s) = (self.r(rm), self.r(rs));
        match (i >> 21) & 3 {
            0 => {
                let p = half(m, x) * half(s, y);
                let (r, q) = sat_add_flag(p, self.r(rn) as i32);
                if q {
                    self.set_q();
                }
                self.w(rd, r);
            }
            1 => {
                let p = ((m as i32 as i64 * half(s, y) as i64) >> 16) as i32;
                if x {
                    self.w(rd, p as u32); // SMULWy
                } else {
                    let (r, q) = sat_add_flag(p, self.r(rn) as i32);
                    if q {
                        self.set_q();
                    }
                    self.w(rd, r);
                }
            }
            2 => {
                let p = half(m, x) as i64 * half(s, y) as i64;
                let acc = ((self.r(rd) as u64) << 32 | self.r(rn) as u64) as i64;
                let r = acc.wrapping_add(p) as u64;
                self.w(rn, r as u32);
                self.w(rd, (r >> 32) as u32);
            }
            _ => {
                let p = half(m, x) * half(s, y);
                self.w(rd, p as u32);
            }
        }
        Ok(())
    }

    pub(super) fn arm_msr(&mut self, i: u32, v: u32) -> R<()> {
        let fields = (i >> 16) & 0xF;
        let mut mask = 0u32;
        for b in 0..4 {
            if fields & (1 << b) != 0 {
                mask |= 0xFF << (8 * b);
            }
        }
        if i & (1 << 22) != 0 {
            let s = self.spsr();
            self.set_spsr((s & !mask) | (v & mask));
        } else {
            if self.is_user() {
                mask &= 0xF800_0000;
            }
            mask &= !0x20; // T is not writable by MSR
            let c = self.cpsr_full();
            self.set_cpsr((c & !mask) | (v & mask));
        }
        Ok(())
    }

    pub(super) fn arm_mul_or_extra(&mut self, i: u32) -> R<()> {
        let sh = (i >> 5) & 3;
        if sh == 0 {
            if i & 0x0F00_0000 == 0x0100_0000 {
                // SWP / SWPB
                let rn = ((i >> 16) & 0xF) as usize;
                let rd = ((i >> 12) & 0xF) as usize;
                let rm = (i & 0xF) as usize;
                let a = self.r(rn);
                let src = self.r(rm);
                if i & (1 << 22) != 0 {
                    let old = self.ld8(a)?;
                    self.st8(a, src)?;
                    self.w(rd, old);
                } else {
                    let old = self.ld32(a)?;
                    self.st32(a, src)?;
                    self.w(rd, old);
                }
                return Ok(());
            }
            let rd = ((i >> 16) & 0xF) as usize;
            let rn = ((i >> 12) & 0xF) as usize;
            let rs = ((i >> 8) & 0xF) as usize;
            let rm = (i & 0xF) as usize;
            let s = i & (1 << 20) != 0;
            if i & (1 << 23) == 0 {
                // MUL / MLA
                let mut r = self.r(rm).wrapping_mul(self.r(rs));
                if i & (1 << 21) != 0 {
                    r = r.wrapping_add(self.r(rn));
                }
                self.w(rd, r);
                if s {
                    self.set_nz(r);
                }
            } else {
                // UMULL / UMLAL / SMULL / SMLAL (rd = hi, rn = lo)
                let (a, b) = (self.r(rm), self.r(rs));
                let mut r = if i & (1 << 22) != 0 {
                    (a as i32 as i64).wrapping_mul(b as i32 as i64) as u64
                } else {
                    a as u64 * b as u64
                };
                if i & (1 << 21) != 0 {
                    r = r.wrapping_add((self.r(rd) as u64) << 32 | self.r(rn) as u64);
                }
                self.w(rn, r as u32);
                self.w(rd, (r >> 32) as u32);
                if s {
                    self.cpsr = (self.cpsr & 0x3FFF_FFFF) | ((r >> 32) as u32 & 0x8000_0000) | ((r == 0) as u32) << 30;
                }
            }
            return Ok(());
        }
        // halfword / signed / doubleword transfers
        let p = i & (1 << 24) != 0;
        let u = i & (1 << 23) != 0;
        let wb = i & (1 << 21) != 0;
        let l = i & (1 << 20) != 0;
        let rn = ((i >> 16) & 0xF) as usize;
        let rd = ((i >> 12) & 0xF) as usize;
        let off = if i & (1 << 22) != 0 { ((i >> 4) & 0xF0) | (i & 0xF) } else { self.r((i & 0xF) as usize) };
        let base = self.r(rn);
        let moved = if u { base.wrapping_add(off) } else { base.wrapping_sub(off) };
        let addr = if p { moved } else { base };
        let writeback = !p || wb;
        match (l, sh) {
            (true, _) => {
                let v = match sh {
                    1 => self.ld16(addr)?,
                    2 => self.ld8(addr)? as u8 as i8 as i32 as u32,
                    _ => self.ld16(addr)? as u16 as i16 as i32 as u32,
                };
                if writeback {
                    self.w(rn, moved);
                }
                self.w(rd, v);
            }
            (false, 1) => {
                let v = self.r(rd);
                self.st16(addr, v)?;
                if writeback {
                    self.w(rn, moved);
                }
            }
            (false, 2) => {
                // LDRD
                let lo = self.ld32(addr)?;
                let hi = self.ld32(addr.wrapping_add(4))?;
                if writeback {
                    self.w(rn, moved);
                }
                self.w(rd & !1, lo);
                self.w((rd & !1) + 1, hi);
            }
            _ => {
                // STRD
                let (lo, hi) = (self.r(rd & !1), self.r((rd & !1) + 1));
                self.st32(addr, lo)?;
                self.st32(addr.wrapping_add(4), hi)?;
                if writeback {
                    self.w(rn, moved);
                }
            }
        }
        Ok(())
    }

    pub(super) fn arm_ldr_str(&mut self, i: u32, off: u32) -> R<()> {
        let p = i & (1 << 24) != 0;
        let u = i & (1 << 23) != 0;
        let byte = i & (1 << 22) != 0;
        let wb = i & (1 << 21) != 0;
        let l = i & (1 << 20) != 0;
        let rn = ((i >> 16) & 0xF) as usize;
        let rd = ((i >> 12) & 0xF) as usize;
        let base = self.r(rn);
        let moved = if u { base.wrapping_add(off) } else { base.wrapping_sub(off) };
        let addr = if p { moved } else { base };
        let user = !p && wb; // LDRT / STRT
        let writeback = !p || wb;
        if l {
            let v = match (byte, user) {
                (true, false) => self.ld8(addr)?,
                (false, false) => self.ld32(addr)?,
                (true, true) => self.ld_user(addr, 1)?,
                (false, true) => self.ld_user(addr, 4)?,
            };
            if writeback {
                self.w(rn, moved);
            }
            if rd == 15 {
                self.bx(v);
            } else {
                self.regs[rd] = v;
            }
        } else {
            let v = self.r(rd);
            match (byte, user) {
                (true, false) => self.st8(addr, v)?,
                (false, false) => self.st32(addr, v)?,
                (true, true) => self.st_user(addr, 1, v)?,
                (false, true) => self.st_user(addr, 4, v)?,
            }
            if writeback {
                self.w(rn, moved);
            }
        }
        Ok(())
    }

    pub(super) fn arm_ldm_stm(&mut self, i: u32) -> R<()> {
        let p = i & (1 << 24) != 0;
        let u = i & (1 << 23) != 0;
        let s = i & (1 << 22) != 0;
        let wb = i & (1 << 21) != 0;
        let l = i & (1 << 20) != 0;
        let rn = ((i >> 16) & 0xF) as usize;
        let list = i & 0xFFFF;
        let n = list.count_ones();
        let base = self.regs[rn];
        let (start, new_base) = match (p, u) {
            (false, true) => (base, base.wrapping_add(4 * n)),
            (true, true) => (base.wrapping_add(4), base.wrapping_add(4 * n)),
            (false, false) => (base.wrapping_sub(4 * n).wrapping_add(4), base.wrapping_sub(4 * n)),
            (true, false) => (base.wrapping_sub(4 * n), base.wrapping_sub(4 * n)),
        };
        // A direct transfer is safe only on the normal register bank. The
        // original per-word implementation handles exceptions, IO, user-bank
        // access, hooks, page boundaries and self-modifying code.
        if !s && rn != 15 {
            if l {
                if let Some(pc) = self.load_reg_list_fast(start, list) {
                    if wb && list & (1 << rn) == 0 { self.regs[rn] = new_base; }
                    if let Some(v) = pc { self.bx(v); }
                    return Ok(());
                }
            } else if self.store_reg_list_fast(start, list) {
                if wb { self.regs[rn] = new_base; }
                return Ok(());
            }
        }
        let mut a = start;
        if l {
            let user_bank = s && list & 0x8000 == 0;
            let mut vals = [0u32; 16];
            for r in 0..16 {
                if list & (1 << r) != 0 {
                    vals[r] = self.ld32(a)?;
                    a = a.wrapping_add(4);
                }
            }
            if wb && list & (1 << rn) == 0 {
                self.regs[rn] = new_base;
            }
            for r in 0..15 {
                if list & (1 << r) != 0 {
                    if user_bank {
                        self.set_user_reg(r, vals[r]);
                    } else {
                        self.regs[r] = vals[r];
                    }
                }
            }
            if list & 0x8000 != 0 {
                if s {
                    let spsr = self.spsr();
                    self.set_cpsr(spsr);
                    self.jump(vals[15]);
                } else {
                    self.bx(vals[15]);
                }
            }
        } else {
            for r in 0..16 {
                if list & (1 << r) != 0 {
                    let v = if r == 15 {
                        self.pc.wrapping_add(8)
                    } else if s {
                        self.user_reg(r)
                    } else {
                        self.regs[r]
                    };
                    self.st32(a, v)?;
                    a = a.wrapping_add(4);
                }
            }
            if wb {
                self.regs[rn] = new_base;
            }
        }
        Ok(())
    }

    pub(super) fn arm_mcr_mrc(&mut self, i: u32) -> R<()> {
        let cp = (i >> 8) & 0xF;
        if cp != 15 || self.is_user() {
            return Err(Ex::Undef);
        }
        let opc1 = (i >> 21) & 7;
        let crn = (i >> 16) & 0xF;
        let rd = ((i >> 12) & 0xF) as usize;
        let opc2 = (i >> 5) & 7;
        let crm = i & 0xF;
        if i & (1 << 20) != 0 {
            let v = self.cp15_read(opc1, crn, crm, opc2).ok_or(Ex::Undef)?;
            if rd == 15 {
                self.cpsr = (self.cpsr & 0x0FFF_FFFF) | (v & 0xF000_0000);
            } else {
                self.regs[rd] = v;
            }
            Ok(())
        } else {
            let v = self.r(rd);
            match self.cp15_write(opc1, crn, crm, opc2, v) {
                Ok(true) => Err(Ex::Wfi),
                Ok(false) => Ok(()),
                Err(()) => Err(Ex::Undef),
            }
        }
    }
}

#[inline(always)]
fn sat_add_flag(a: i32, b: i32) -> (u32, bool) {
    match a.checked_add(b) {
        Some(r) => (r as u32, false),
        None => (a.wrapping_add(b) as u32, true), // SMLA: wraps, sets Q
    }
}

#[cfg(test)]
impl<'a> Cpu<'a>{
    fn arm_ldm_reference(&mut self, i: u32) -> R<()> {
        let p = i & (1 << 24) != 0;
        let u = i & (1 << 23) != 0;
        let s = i & (1 << 22) != 0;
        let wb = i & (1 << 21) != 0;
        let l = i & (1 << 20) != 0;
        let rn = ((i >> 16) & 0xF) as usize;
        let list = i & 0xFFFF;
        let n = list.count_ones();
        let base = self.regs[rn];
        let (start, new_base) = match (p, u) {
            (false, true) => (base, base.wrapping_add(4 * n)),
            (true, true) => (base.wrapping_add(4), base.wrapping_add(4 * n)),
            (false, false) => (base.wrapping_sub(4 * n).wrapping_add(4), base.wrapping_sub(4 * n)),
            (true, false) => (base.wrapping_sub(4 * n), base.wrapping_sub(4 * n)),
        };
        let mut a = start;
        if l {
            let user_bank = s && list & 0x8000 == 0;
            let mut vals = [0u32; 16];
            for r in 0..16 {
                if list & (1 << r) != 0 {
                    vals[r] = self.ld32(a)?;
                    a = a.wrapping_add(4);
                }
            }
            if wb && list & (1 << rn) == 0 {
                self.regs[rn] = new_base;
            }
            for r in 0..15 {
                if list & (1 << r) != 0 {
                    if user_bank {
                        self.set_user_reg(r, vals[r]);
                    } else {
                        self.regs[r] = vals[r];
                    }
                }
            }
            if list & 0x8000 != 0 {
                if s {
                    let spsr = self.spsr();
                    self.set_cpsr(spsr);
                    self.jump(vals[15]);
                } else {
                    self.bx(vals[15]);
                }
            }
        } else {
            for r in 0..16 {
                if list & (1 << r) != 0 {
                    let v = if r == 15 {
                        self.pc.wrapping_add(8)
                    } else if s {
                        self.user_reg(r)
                    } else {
                        self.regs[r]
                    };
                    self.st32(a, v)?;
                    a = a.wrapping_add(4);
                }
            }
            if wb {
                self.regs[rn] = new_base;
            }
        }
        Ok(())
    }

}

#[cfg(test)]
mod multi_transfer_tests {
    use super::*;
    use crate::cpu::{Prot, HookType, RegisterARM};
    const BASE: u32 = 0x1000_0000;
    fn pair() -> (Cpu<'static>,Cpu<'static>) {
        let init=|| {
            let mut c=Cpu::new();
            c.mem_map(BASE as u64,8192,Prot::ALL).unwrap();
            c
        };
        (init(),init())
    }
    fn reset(c:&mut Cpu<'_>, base:u32,rn:usize,seed:u32){
        for j in 0..16{c.regs[j]=seed.rotate_left(j as u32)^0x9e37_79b9_u32.wrapping_mul(j as u32+1);}
        c.regs[rn]=base;
        c.pc=0x1234_5678;
        c.thumb=false;
        c.jumped=false;c.brk=false;c.next=0;
        c.mem_write(BASE as u64,&[0xaa;8192]).unwrap();
        c.reg_write(RegisterARM::CPSR,0xd3).unwrap();
        c.set_spsr(0x13);
        // Prime both pages exactly as repeated native guest accesses do.
        let _=c.ld32(BASE);
        let _=c.ld32(BASE+4096);
    }
    fn matches(a:&Cpu<'_>,b:&Cpu<'_>){
        assert_eq!(a.regs,b.regs);assert_eq!(a.pc,b.pc);assert_eq!(a.cpsr,b.cpsr);
        assert_eq!(a.spsr,b.spsr);assert_eq!(a.thumb,b.thumb);assert_eq!(a.next,b.next);
        assert_eq!(a.jumped,b.jumped);assert_eq!(a.brk,b.brk);assert_eq!(a.far,b.far);assert_eq!(a.dfsr,b.dfsr);
        assert_eq!(a.stat_smc,b.stat_smc);
        assert_eq!(a.mem_read_as_vec(BASE as u64,8192).unwrap(),b.mem_read_as_vec(BASE as u64,8192).unwrap());
    }
    #[test]
    fn original_vs_batched_all_modes_and_edge_addresses(){
        let (mut a,mut b)=pair();
        for base in [BASE+128,BASE+137,BASE+4096-12,BASE+4096+8]{
          for puwb in 0..8{
            for load in 0..2{
              for s in 0..2{
                for list in [0,1,0x7e,0x2b80,0xc003,0xffff] {
                  let rn=13usize;let seed=base^list^puwb;
                  reset(&mut a,base,rn,seed);reset(&mut b,base,rn,seed);
                  let pu=((puwb&4)>>2)<<24 | ((puwb&2)>>1)<<23;
                  let i=0xe8000000|pu|(s<<22)|((puwb&1)<<21)|(load<<20)|((rn as u32)<<16)|list;
                  let x=a.arm_ldm_reference(i);let y=b.arm_ldm_stm(i);
                  match (x,y) {
                    (Ok(()),Ok(()))=>{},
                    (Err(x),Err(y))=>{
                      assert_eq!(std::mem::discriminant(&x),std::mem::discriminant(&y));
                      if let (Ex::Err(x),Ex::Err(y)) = (x,y) {assert_eq!(x,y);}
                    }
                    _=>panic!("different transfer outcome"),
                  }
                  matches(&a,&b);
                }
              }
            }
          }
        }
    }
    #[test]
    fn stores_touching_decoded_code_must_use_original_smc_path(){
        let(mut a,mut b)=pair();
        for c in [&mut a,&mut b]{
            reset(c,BASE+64,13,0x7341);
            // ARM MOV r0,r0 followed by no-op and decode; writes below must hit.
            c.mem_write((BASE+64)as u64,&0xe1a00000u32.to_le_bytes()).unwrap();
            c.insn_limit=c.icount+1;
            c.emu_start((BASE+64)as u64,0,0,0).unwrap();
            let _=c.ld32(BASE);
            c.brk=false;c.jumped=false;c.pc=BASE+128;
            assert!(c.code_range_overlaps(BASE+64,8));
            assert!(c.transfer_ptr(BASE+64,2,true).is_none());
            c.regs[13]=BASE+64;
        }
        let i=0xe88d0003; // STMIA r13,{r0,r1} (no writeback)
        assert!(a.arm_ldm_reference(i).is_ok());assert!(b.arm_ldm_stm(i).is_ok());
        assert!(a.brk);assert!(b.brk);matches(&a,&b);
    }
    #[test]
    fn hooks_disable_direct_ram_transfer_and_preserve_per_word_order(){
        use std::{rc::Rc,cell::RefCell};
        let (mut a,mut b)=pair();
        let xa=Rc::new(RefCell::new(Vec::new()));
        let xb=Rc::new(RefCell::new(Vec::new()));
        for (c,log) in [(&mut a,xa.clone()),(&mut b,xb.clone())]{
            reset(c,BASE+0x100,13,0x56);
            let log2=log.clone();
            c.add_mem_hook(HookType::MEM_READ | HookType::MEM_WRITE,BASE as u64,(BASE+8191)as u64,
                  move |_,ty,addr,size,v|{log2.borrow_mut().push((ty,addr,size,v));true}).unwrap();
            assert!(c.transfer_ptr(BASE+0x100,3,true).is_none());
            assert!(c.transfer_ptr(BASE+0x100,3,false).is_none());
        }
        let i=0xe8ad0007;
        assert!(a.arm_ldm_reference(i).is_ok());assert!(b.arm_ldm_stm(i).is_ok());
        assert_eq!(*xa.borrow(),*xb.borrow());matches(&a,&b);
        assert_eq!(xa.borrow().len(),3);
    }
    #[test]
    fn mmio_order_read_and_write_match_and_never_batched(){
        use std::{rc::Rc,cell::RefCell};
        let (mut a,mut b)=pair();
        let xa=Rc::new(RefCell::new(Vec::<(bool,u64,usize,u64)>::new()));
        let xb=Rc::new(RefCell::new(Vec::<(bool,u64,usize,u64)>::new()));
        let dev=BASE+8192;
        for (c,log) in [(&mut a,xa.clone()),(&mut b,xb.clone())]{
            reset(c,dev+32,13,0x88);
            let reads=log.clone();let writes=log.clone();
            c.mmio_map(dev as u64,4096,
               Some(move |_:&mut Cpu<'_>,addr,size| {reads.borrow_mut().push((false,addr,size,0));0x3456_7000+addr}),
               Some(move |_:&mut Cpu<'_>,addr,size,v| {writes.borrow_mut().push((true,addr,size,v));})).unwrap();
            assert!(c.transfer_ptr(dev+32,3,true).is_none());
            assert!(c.transfer_ptr(dev+32,3,false).is_none());
        }
        for i in [0xe88d0007,0xe89d0007] {
            assert!(a.arm_ldm_reference(i).is_ok());
            assert!(b.arm_ldm_stm(i).is_ok());matches(&a,&b);
        }
        assert_eq!(*xa.borrow(),*xb.borrow());assert_eq!(xa.borrow().len(),6);
    }
    #[test]
    fn partial_unmapped_and_alignment_faults_preserve_original_effects(){
        let (mut a,mut b)=pair();
        for (base,alignment) in [(BASE+8192-4,false),(BASE+129,true)] {
            for i in [0xe8ad0007,0xe8bd0007] {
                for c in [&mut a,&mut b]{
                    reset(c,base,13,0xad);
                    if alignment{c.sctlr|=2;} else {c.sctlr&=!2;}
                    c.flush_tlb();
                    let _=c.ld32(base&!3);
                    assert!(c.transfer_ptr(base,3,false).is_none());
                    assert!(c.transfer_ptr(base,3,true).is_none());
                }
                let x=a.arm_ldm_reference(i);let y=b.arm_ldm_stm(i);
                match (x,y){
                    (Err(x),Err(y))=>{
                       assert_eq!(std::mem::discriminant(&x),std::mem::discriminant(&y));
                       if let(Ex::Err(x),Ex::Err(y))=(x,y){assert_eq!(x,y);}
                    }
                    _=>panic!("expected matching fault"),
                }
                matches(&a,&b);
            }
        }
    }

}

#[cfg(test)]
mod independent_multi_transfer_tests {
    use super::*;
    use crate::cpu::{Prot, RegisterARM as Reg};
    use std::{cell::RefCell,rc::Rc};

    const PA:u32=0x1000_0000;
    const TTBR:u32=0x2000_0000;
    const L2:u32=TTBR+0x4000;
    const VA:u32=0x4000_0000;
    fn put(c:&mut Cpu<'_>,a:u32,v:u32){c.mem_write(a as u64,&v.to_le_bytes()).unwrap()}
    fn map(c:&mut Cpu<'_>,v:u32,p:u32,ap:u32){
        put(c, TTBR+4*(v>>20), L2|1);
        put(c, L2+4*((v>>12)&255), p|2|ap<<4);
    }
    fn initial()->Cpu<'static>{
        let mut c=Cpu::new();
        c.mem_map(PA as u64,0x4000,Prot::ALL).unwrap();
        c.mem_map(TTBR as u64,0x5000,Prot::ALL).unwrap();
        c.cp15_write(0,2,0,0,TTBR).unwrap();
        c.cp15_write(0,3,0,0,1).unwrap(); // client domain checks permissions
        c.cp15_write(0,1,0,0,1).unwrap();
        c.set_cpsr(0x10); // user
        c
    }
    fn compare(a:&Cpu<'_>,b:&Cpu<'_>){
        assert_eq!(a.regs,b.regs);
        assert_eq!((a.pc,a.next,a.cpsr,a.thumb,a.jumped,a.brk,a.stop,a.far,a.dfsr,a.icount),
                   (b.pc,b.next,b.cpsr,b.thumb,b.jumped,b.brk,b.stop,b.far,b.dfsr,b.icount));
        assert_eq!(a.stat_smc,b.stat_smc);
        assert_eq!(a.mem_read_as_vec(PA as u64,0x4000).unwrap(),b.mem_read_as_vec(PA as u64,0x4000).unwrap());
    }
    fn errmatch(x:R<()>,y:R<()>){
        match(x,y){
            (Ok(()),Ok(()))=>{},
            (Err(x),Err(y))=>{assert_eq!(std::mem::discriminant(&x),std::mem::discriminant(&y));if let(Ex::Err(a),Ex::Err(b))=(x,y){assert_eq!(a,b)}},
            _=>panic!("different effects"),
        }
    }
    #[test]
    fn permissions_domain_privilege_and_fcse_change_invalidate_warmed_translations(){
        let(mut a,mut b)=(initial(),initial());
        for c in [&mut a,&mut b]{
            map(c,VA,PA,0xaa); // all four subpages AP=2, user read only
            map(c,VA+4096,PA+4096,0xff);
            put(c,PA+0x100,0x1234);put(c,PA+0x104,0x5678);
            c.regs[13]=VA+0x100;
            assert_eq!(c.ld32(c.regs[13]).ok().unwrap(),0x1234);
            assert!(c.transfer_ptr(VA+0x100,2,false).is_some());
            assert!(c.transfer_ptr(VA+0x100,2,true).is_none());
        }
        errmatch(a.arm_ldm_reference(0xe89d0003),b.arm_ldm_stm(0xe89d0003));compare(&a,&b);
        errmatch(a.arm_ldm_reference(0xe88d0003),b.arm_ldm_stm(0xe88d0003));compare(&a,&b);
        assert_eq!((a.far,a.dfsr),(VA+0x100,0xf));
        for c in [&mut a,&mut b]{
            c.set_cpsr(0x13);c.regs[13]=VA+0x100;
            assert!(c.transfer_ptr(VA+0x100,2,true).is_none()); // stale user tag cleared
            assert!(c.ld32(VA+0x100).is_ok());
            assert!(c.transfer_ptr(VA+0x100,2,true).is_some());
            c.regs[0]=0x1122;c.regs[1]=0x3344;
        }
        errmatch(a.arm_ldm_reference(0xe88d0003),b.arm_ldm_stm(0xe88d0003));compare(&a,&b);
        assert_eq!(a.phys_word(PA+0x104),0x3344);
        for c in [&mut a,&mut b]{
            c.cp15_write(0,3,0,0,0).unwrap();
            assert!(c.transfer_ptr(VA+0x100,2,false).is_none());
            assert!(c.transfer_ptr(VA+0x100,2,true).is_none());
        }
        errmatch(a.arm_ldm_reference(0xe89d0003),b.arm_ldm_stm(0xe89d0003));compare(&a,&b);
        assert_eq!(a.dfsr,0xb);

        // FCSE changes virtual-to-physical identity for the same low VA;
        // use different L2 tables to establish distinct page identities.
        let low=0x1000u32;let fcse=0x0200_0000u32;
        let l2b=L2+0x400;
        for c in [&mut a,&mut b]{
            c.cp15_write(0,3,0,0,1).unwrap();
            put(c,TTBR,L2|1); put(c,L2+4,PA|0xff2);
            put(c,TTBR+4*(fcse>>20),l2b|1);put(c,l2b+4,(PA+4096)|0xff2);
            put(c,PA,0x1010);put(c,PA+4096,0x2020);
            c.regs[13]=low;
            assert_eq!(c.ld32(low).ok().unwrap(),0x1010);
            assert!(c.transfer_ptr(low,2,false).is_some());
            c.cp15_write(0,13,0,0,fcse).unwrap();
            assert!(c.transfer_ptr(low,2,false).is_none());
            assert_eq!(c.ld32(low).ok().unwrap(),0x2020);
            assert!(c.transfer_ptr(low,2,false).is_some());
            // Context-ID register does not change translation in original
            // core. Its current semantics must stay identical, not be
            // accidentally used as a substitute for the original TLB flush.
            c.cp15_write(0,13,0,1,0x42).unwrap();
        }
        errmatch(a.arm_ldm_reference(0xe89d0003),b.arm_ldm_stm(0xe89d0003));compare(&a,&b);
        assert_eq!(a.regs[0],0x2020);
    }

    #[test]
    fn unequal_subpage_permissions_force_partial_fault_fallback(){
        let(mut a,mut b)=(initial(),initial());
        for c in [&mut a,&mut b]{
            // First 1 KiB AP3 writable/visible; second AP1 inaccessible to user.
            // Page cannot have one 4K TLB entry. STM must commit first word only.
            map(c,VA,PA,0x57); // AP 3,1,1,1
            c.regs[13]=VA+1020;c.regs[0]=0x1234;c.regs[1]=0x5678;
            assert!(c.ld32(VA+1020).is_ok());
            assert!(c.transfer_ptr(VA+1020,2,true).is_none());
            assert!(c.transfer_ptr(VA+1020,2,false).is_none());
        }
        errmatch(a.arm_ldm_reference(0xe8ad0003),b.arm_ldm_stm(0xe8ad0003));compare(&a,&b);
        assert_eq!(a.phys_word(PA+1020),0x1234);assert_eq!(a.phys_word(PA+1024),0);
        assert_eq!((a.regs[13],a.far,a.dfsr),(VA+1020,VA+1024,0xf));
        for c in [&mut a,&mut b]{c.regs[0]=0x9191;c.regs[1]=0x8282;}
        errmatch(a.arm_ldm_reference(0xe8bd0003),b.arm_ldm_stm(0xe8bd0003));compare(&a,&b);
        // Original LDM commits no destination register until all reads succeed.
        assert_eq!((a.regs[0],a.regs[1],a.regs[13]),(0x9191,0x8282,VA+1020));
    }

    #[test]
    fn physical_alias_shared_code_page_uses_precise_guard_and_breaks_on_overlap(){
        let(mut a,mut b)=(initial(),initial());
        for c in [&mut a,&mut b]{
            map(c,VA,PA,0xff);map(c,VA+4096,PA,0xff);
            put(c,PA+0x100,0xe3a00001); // MOV r0,#1
            put(c,PA+0x104,0xeafffffe);
            c.emu_start((VA+0x100)as u64,0,0,1).unwrap();
            // First neighboring write conservatively invalidates old code
            // line, then re-decode activates precise halfword tracking.
            put(c,PA+0x120,0);
            c.emu_start((VA+0x100)as u64,0,0,1).unwrap();
            assert!(c.code_coverage.contains_key(&(PA>>12)));
            let v=VA+4096+0x120;
            assert!(c.ld32(v).is_ok());assert!(c.wr_fast(v,8).is_none());
            assert!(c.transfer_ptr(v,2,true).is_some()); // same coarse 256-byte line, nonoverlap
            c.regs[13]=v;c.regs[0]=0x1122;c.regs[1]=0x3344;c.brk=false;
        }
        let old=a.stat_smc;
        errmatch(a.arm_ldm_reference(0xe88d0003),b.arm_ldm_stm(0xe88d0003));compare(&a,&b);
        assert_eq!(a.stat_smc,old);
        assert_eq!((a.phys_word(PA+0x120),a.phys_word(PA+0x124)),(0x1122,0x3344));
        for c in [&mut a,&mut b]{
            let v=VA+4096+0x100;
            c.regs[13]=v;c.regs[0]=0xe3a00009;c.regs[1]=0xeafffffe;c.brk=false;
            assert!(c.transfer_ptr(v,2,true).is_none());
        }
        errmatch(a.arm_ldm_reference(0xe88d0003),b.arm_ldm_stm(0xe88d0003));compare(&a,&b);
        assert_eq!(a.stat_smc,old+1);assert!(a.brk);
        for c in [&mut a,&mut b]{c.emu_start((VA+0x100)as u64,0,0,1).unwrap();}
        compare(&a,&b);assert_eq!(a.regs[0],9);
    }

    #[test]
    fn remap_warmed_ram_to_mmio_and_cross_top_wrap_never_direct(){
        let(mut a,mut b)=(Cpu::new(),Cpu::new());
        let xa=Rc::new(RefCell::new(Vec::new()));let xb=Rc::new(RefCell::new(Vec::new()));
        for(c,log)in[(&mut a,xa.clone()),(&mut b,xb.clone())]{
            c.mem_map(PA as u64,4096,Prot::ALL).unwrap();
            c.mem_map(0xfffff000,4096,Prot::ALL).unwrap();c.mem_map(0,4096,Prot::ALL).unwrap();
            c.regs[13]=0xffff_fffc;c.regs[0]=0x4242;c.regs[1]=0x8181;
            assert!(c.ld32(0xffff_fffc).is_ok());assert!(c.ld32(0).is_ok());
            assert!(c.transfer_ptr(0xffff_fffc,2,true).is_none());
            assert!(c.transfer_ptr(0xffff_fffc,2,false).is_none());
            assert!(c.ld32(PA).is_ok());assert!(c.transfer_ptr(PA,2,true).is_some());
            c.mmio_map(PA as u64,4096,None::<fn(&mut Cpu<'_>,u64,usize)->u64>,
                Some(move |_:&mut Cpu<'_>,addr,size,value|log.borrow_mut().push((addr,size,value)))).unwrap();
            assert!(c.transfer_ptr(PA,2,true).is_none());assert!(c.transfer_ptr(PA,2,false).is_none());
        }
        errmatch(a.arm_ldm_reference(0xe88d0003),b.arm_ldm_stm(0xe88d0003));
        for c in [&a,&b]{assert_eq!(c.phys_word(0xffff_fffc),0x4242);assert_eq!(c.phys_word(0),0x8181);}
        for c in [&mut a,&mut b]{c.regs[13]=PA;}
        errmatch(a.arm_ldm_reference(0xe88d0003),b.arm_ldm_stm(0xe88d0003));
        assert_eq!(*xa.borrow(),*xb.borrow());assert_eq!(xa.borrow().len(),2);
    }

    #[test]
    fn execution_fault_reports_one_abort_at_faulting_instruction_after_partial_stm() {
        // Actual execution, not a direct instruction helper call: MMU
        // permission fault on second word must still deliver the same
        // abort at exact original instruction count and preserve first
        // STM store without base writeback.
        let mut c=initial();
        map(&mut c,VA,PA,0x57);
        map(&mut c,VA+0x2000,PA+0x2000,0xff);
        put(&mut c,PA+0x2000,0xe8ad0003);
        put(&mut c,PA+0x2004,0xe3a02077);
        c.regs[13]=VA+1020;c.regs[0]=0x44;c.regs[1]=0x55;c.regs[2]=0;
        let events=Rc::new(RefCell::new(Vec::new()));let trace=events.clone();
        c.add_intr_hook(move |cpu,n| {
            trace.borrow_mut().push((n,cpu.icount,cpu.pc,cpu.far,cpu.dfsr));
            cpu.emu_stop().unwrap();
        }).unwrap();
        assert!(c.ld32(VA+1020).is_ok());
        c.emu_start((VA+0x2000)as u64,0,0,10).unwrap();
        assert_eq!(&*events.borrow(),&[(4,1,VA+0x2000,VA+1024,0xf)]);
        assert_eq!((c.icount,c.pc,c.regs[13],c.regs[2]),(1,VA+0x2000,VA+1020,0));
        assert_eq!((c.phys_word(PA+1020),c.phys_word(PA+1024)),(0x44,0));
    }
    #[test]
    fn exact_instruction_budget_and_irq_at_following_instruction(){
        let mut c=Cpu::new();
        c.mem_map(PA as u64,0x2000,Prot::ALL).unwrap();
        put(&mut c,PA,0xe8bd8001); // LDMIA sp!, {r0,pc}, interworking
        put(&mut c,PA+0x1000,0x11223344);put(&mut c,PA+0x1004,PA+0x101);
        c.regs[13]=PA+0x1000;
        assert!(c.ld32(PA+0x1000).is_ok());assert!(c.transfer_ptr(PA+0x1000,2,false).is_some());
        c.emu_start(PA as u64,0,0,1).unwrap();
        assert_eq!((c.icount,c.pc,c.thumb,c.regs[0],c.regs[13]),(1,PA+0x100,true,0x11223344,PA+0x1008));
        // Separate actual ARM block, code hook on next instruction raises an
        // IRQ with IRQs enabled. Exactly the grouped transfer retires.
        put(&mut c,PA+0x200,0xe88d0003);put(&mut c,PA+0x204,0xe3a02077);
        c.set_cpsr(0x13);c.regs[13]=PA+0x1040;c.regs[0]=0x11;c.regs[1]=0x22;
        let fired=Rc::new(RefCell::new(0));let f=fired.clone();
        c.add_code_hook((PA+0x204)as u64,(PA+0x204)as u64,move|cpu,_,_|{
            *f.borrow_mut()+=1;cpu.irq_request(true);
        }).unwrap();
        assert!(c.ld32(PA+0x1040).is_ok());assert!(c.transfer_ptr(PA+0x1040,2,true).is_some());
        c.emu_start((PA+0x200)as u64,0,0,10).unwrap();
        assert_eq!((c.icount,c.pc,*fired.borrow()),(2,PA+0x204,1));
        assert_eq!((c.phys_word(PA+0x1040),c.phys_word(PA+0x1044)),(0x11,0x22));
    }
}
