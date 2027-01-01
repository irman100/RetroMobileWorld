// Isolated MCUSW relocation-helper experiment. It is NOT a boot or ROM HLE.
// No source payload is written to disk or printed.
use c3emu::fpsx::Fpsx;
use c3emu::uc::{new_cpu, Prot, RegisterARM};
use std::error::Error;
use std::fs::File;
use std::io::Read;
use zip::ZipArchive;

const HELPER_OFFSET: u32 = 0x4976;
const LITERAL_OFFSET: usize = 0x4A0C;
const PAGE_OFFSET: u32 = 0x4000;
const PAGE_SIZE: u32 = 0x1000;
const STOP_OFFSET: u32 = 0x4FF0;

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn helper_probe(data: &[u8], load: u32, link: u32) -> Result<(u32, u64), Box<dyn Error>> {
    let mut cpu = new_cpu().map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    let page = load.checked_add(PAGE_OFFSET).ok_or("page address overflow")?;
    cpu.mem_map(page as u64, PAGE_SIZE as u64, Prot::ALL)
        .map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    let slice = data.get(PAGE_OFFSET as usize..(PAGE_OFFSET + PAGE_SIZE) as usize).ok_or("truncated helper page")?;
    cpu.mem_write(page as u64, slice).map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    let stop = load.checked_add(STOP_OFFSET).ok_or("stop overflow")?;
    cpu.reg_write(RegisterARM::R0, link as u64).map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    cpu.reg_write(RegisterARM::LR, (stop | 1) as u64).map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    cpu.reg_write(RegisterARM::CPSR, 0xF3).map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    let begin = load.checked_add(HELPER_OFFSET).ok_or("entry overflow")? | 1;
    let before = cpu.icount;
    cpu.emu_start(begin as u64, stop as u64, 0, 16)
        .map_err(|e| std::io::Error::other(format!("{e:?}")))?;
    let retired = cpu.icount - before;
    let pc = cpu.reg_read(RegisterARM::PC).map_err(|e| std::io::Error::other(format!("{e:?}")))? as u32;
    if pc & !1 != stop || retired != 8 {
        return Err("isolated helper did not return at the bounded stop address".into());
    }
    let returned = cpu.reg_read(RegisterARM::R0).map_err(|e| std::io::Error::other(format!("{e:?}")))? as u32;
    Ok((returned, retired))
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args().nth(1).ok_or("usage: rm217-relocation-check <owner-supplied RM-217.zip>")?;
    let file = File::open(path)?;
    if file.metadata()?.len() > 512 * 1024 * 1024 { return Err("archive too large".into()); }
    let mut zip = ZipArchive::new(file)?;
    let entries: Vec<_> = (0..zip.len()).filter_map(|i| {
        let entry = zip.by_index_raw(i).ok()?;
        entry.name().to_ascii_lowercase().ends_with(".mcusw").then_some(i)
    }).collect();
    if entries.len() != 1 { return Err("expected exactly one MCUSW component".into()); }
    let mut component = zip.by_index(entries[0])?;
    if component.size() > 256 * 1024 * 1024 { return Err("MCUSW component too large".into()); }
    let mut bytes = Vec::new();
    component.by_ref().take(256 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 256 * 1024 * 1024 { return Err("MCUSW component too large".into()); }
    let fpsx = Fpsx::parse(&bytes).map_err(std::io::Error::other)?;
    let image = fpsx.regions.iter().filter(|r| r.name.as_deref() == Some("MCUSW")).max_by_key(|r| r.data.len())
        .ok_or("missing main MCUSW region")?;
    let data = &image.data;
    let entry = word(data, 0x1C).ok_or("bad header")? as usize;
    let link = word(data, entry.checked_add(0x78).ok_or("bad offset")?).ok_or("missing linked base")?;
    if word(data, 0) != Some(0x8097_95A3) || entry != 0x3D0
        || data.len() != 0xD06380 || image.addr != 0x0032_0000 || link != 0xF010_0000
    {
        return Err("unsupported RM-217 07.30 image geometry".into());
    }
    let literal = word(data, LITERAL_OFFSET).ok_or("missing helper literal")?;
    if literal != link.checked_add(HELPER_OFFSET | 1).ok_or("linked helper overflow")? {
        return Err("unsupported helper revision or linked literal mismatch".into());
    }
    for load in [link, image.addr] {
        let (ret, count) = helper_probe(data, load, link)?;
        let alias = link.wrapping_sub(ret);
        println!("load=0x{load:08X} helper_result=0x{ret:08X} allocator_subtraction=0x{alias:08X} instructions={count}");
        if ret != load { return Err("helper behavior disagrees with relocation interpretation".into()); }
    }
    println!("PASS: isolated real helper bytes, not a boot, not ROM hardware proof.");
    Ok(())
}
