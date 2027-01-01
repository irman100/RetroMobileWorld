//! FAT scratch disk adapter from project code; only the self-authored probe is installed.

use std::io::{self, Read, Seek, SeekFrom, Write};

use c3emu::storage::SparseDisk;

/// The disk as a byte stream for fatfs.
pub struct DiskIo<'d> {
    disk: &'d mut SparseDisk,
    pos: u64,
}

impl Read for DiskIo<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = (self.disk.size.saturating_sub(self.pos) as usize).min(buf.len());
        self.disk.read_at(self.pos, &mut buf[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Write for DiskIo<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = (self.disk.size.saturating_sub(self.pos) as usize).min(buf.len());
        if n == 0 && !buf.is_empty() {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "end of disk"));
        }
        self.disk.write_at(self.pos, &buf[..n]);
        self.pos += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for DiskIo<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let p = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::End(d) => self.disk.size as i64 + d,
            SeekFrom::Current(d) => self.pos as i64 + d,
        };
        if p < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

type Fs<'d> = fatfs::FileSystem<DiskIo<'d>>;

fn open(disk: &mut SparseDisk) -> Result<Fs<'_>, String> {
    fatfs::FileSystem::new(DiskIo { disk, pos: 0 }, fatfs::FsOptions::new())
        .map_err(|e| format!("no FAT file system on the phone memory yet ({e}): start the phone once"))
}

fn parts(path: &str) -> Vec<&str> {
    path.split('/').filter(|p| !p.is_empty()).collect()
}

/// Create (or replace) a file, creating the folders on the way.
pub fn write(disk: &mut SparseDisk, path: &str, data: &[u8]) -> Result<(), String> {
    let fs = open(disk)?;
    let ps = parts(path);
    let (name, dirs) = ps.split_last().ok_or("empty path")?;
    let mut d = fs.root_dir();
    for p in dirs {
        d = match d.open_dir(p) {
            Ok(x) => x,
            Err(_) => d.create_dir(p).map_err(|e| format!("{p}: {e}"))?,
        };
    }
    let mut f = d.create_file(name).map_err(|e| format!("{name}: {e}"))?;
    f.truncate().map_err(|e| e.to_string())?;
    f.write_all(data).map_err(|e| format!("{name}: {e}"))?;
    f.flush().map_err(|e| e.to_string())?;
    Ok(())
}
