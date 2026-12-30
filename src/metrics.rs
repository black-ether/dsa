use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

/// Measure a path like the Bash metrics helper: symlinks at the argument
/// follow the target; directory sizes are recursive but do not count the
/// directory inode itself (portable with the Windows-generated golden).
pub fn measure(path: &Path, want_bytes: bool, want_lines: bool) -> Option<(u64, u64)> {
    measure_inner(path, true, want_bytes, want_lines).ok()
}

fn measure_inner(
    path: &Path,
    follow_root: bool,
    want_bytes: bool,
    want_lines: bool,
) -> io::Result<(u64, u64)> {
    let meta = if follow_root {
        fs::metadata(path)?
    } else {
        fs::symlink_metadata(path)?
    };
    let mut bytes = if meta.is_dir() { 0 } else { meta.len() };
    let mut lines = 0u64;
    if meta.is_dir() {
        if !want_bytes {
            return Ok((0, 0));
        }
        for entry in fs::read_dir(path)? {
            let child = entry?.path();
            let (child_bytes, _) = measure_inner(&child, false, true, false)?;
            bytes += child_bytes;
        }
    } else if want_lines && meta.is_file() {
        lines = count_lines(path)?;
    }
    Ok((bytes, lines))
}

fn count_lines(path: &Path) -> io::Result<u64> {
    let mut file = File::open(path)?;
    let mut buf = [0u8; 64 * 1024];
    let mut lines = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(lines);
        }
        lines += buf[..n].iter().filter(|&&b| b == b'\n').count() as u64;
    }
}

pub fn format_size(bytes: Option<u64>) -> String {
    let mut amount = match bytes {
        Some(v) => v,
        None => return "N/A".to_string(),
    };
    const UNITS: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
    let mut unit = 0usize;
    while amount >= 1024 && unit < UNITS.len() - 1 {
        amount /= 1024;
        unit += 1;
    }
    format!("{} {}", amount, UNITS[unit])
}
