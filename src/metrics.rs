use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

/// Measure a path like the Bash metrics helper: symlinks at the argument
/// follow the target; directory sizes are recursive but do not count the
/// directory inode itself (portable with the Windows-generated golden).
pub fn measure(path: &Path, want_bytes: bool, want_lines: bool) -> Option<(u64, u64)> {
    measure_inner(path, true, want_bytes, want_lines, false).ok()
}

/// Like `measure`, but excludes binary/build artifacts from line counts.
pub fn measure_skip_binaries(path: &Path, want_bytes: bool, want_lines: bool) -> Option<(u64, u64)> {
    measure_inner(path, true, want_bytes, want_lines, true).ok()
}

fn measure_inner(
    path: &Path,
    follow_root: bool,
    want_bytes: bool,
    want_lines: bool,
    skip_binaries: bool,
) -> io::Result<(u64, u64)> {
    let meta = if follow_root {
        fs::metadata(path)?
    } else {
        fs::symlink_metadata(path)?
    };
    let mut bytes = if meta.is_dir() { 0 } else { meta.len() };
    let mut lines = 0u64;
    if meta.is_dir() {
        if !want_bytes && !want_lines {
            return Ok((0, 0));
        }
        for entry in fs::read_dir(path)? {
            let child = entry?.path();
            if skip_binaries && crate::filter::is_line_count_skipped(&child) {
                if want_bytes {
                    let (child_bytes, _) =
                        measure_inner(&child, false, true, false, false)?;
                    bytes += child_bytes;
                }
                continue;
            }
            let (child_bytes, child_lines) =
                measure_inner(&child, false, want_bytes, want_lines, skip_binaries)?;
            if want_bytes {
                bytes += child_bytes;
            }
            if want_lines {
                lines += child_lines;
            }
        }
    } else if want_lines && meta.is_file() {
        if !(skip_binaries && crate::filter::is_line_count_skipped(path)) {
            lines = count_lines(path)?;
        }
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


#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dsa-metrics-{}-{}-{}",
            tag,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn directory_lines_are_recursive_sums() {
        let dir = temp_dir("lines");
        fs::create_dir_all(dir.join("a/sub")).unwrap();
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("root.txt"), b"1\n2\n").unwrap();
        fs::write(dir.join("a/one.txt"), b"1\n").unwrap();
        fs::write(dir.join("a/sub/two.txt"), b"1\n2\n3\n").unwrap();
        fs::write(dir.join("b/zero.txt"), b"no newline").unwrap();
        assert_eq!(measure(&dir, false, true).map(|(_, l)| l), Some(6));
        assert_eq!(measure(&dir.join("a"), false, true).map(|(_, l)| l), Some(4));
        assert_eq!(measure(&dir.join("a/sub"), false, true).map(|(_, l)| l), Some(3));
        assert_eq!(measure(&dir.join("b"), false, true).map(|(_, l)| l), Some(0));
        let (bytes, lines) = measure(&dir, true, true).unwrap();
        assert_eq!(lines, 6);
        assert_eq!(bytes, 4 + 2 + 6 + 10);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn skip_binaries_excludes_binary_lines_and_build_dirs() {
        let dir = temp_dir("skipbin");
        fs::create_dir_all(dir.join("target/debug/build/pkg/out")).unwrap();
        fs::write(dir.join("src.rs"), b"one\ntwo\n").unwrap();
        fs::write(dir.join("app.exe"), b"MZ\n\n\n").unwrap();
        fs::write(dir.join("prop.pdb"), b"a\nb\nc\nd\n").unwrap();
        fs::write(
            dir.join("target/debug/build/pkg/out/libx.rlib"),
            b"!<arch>\n\n\n",
        )
        .unwrap();
        assert_eq!(measure(&dir, false, true).map(|(_, l)| l), Some(12));
        assert_eq!(
            measure_skip_binaries(&dir, false, true).map(|(_, l)| l),
            Some(2)
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
