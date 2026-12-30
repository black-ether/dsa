use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::glob::GlobMatcher;
use crate::util::ascii_lower;

pub enum IsolatePattern {
    Bin,
    BinaryFile,
    Glob(GlobMatcher),
}

#[derive(Clone, Debug)]
pub struct MatchSpec {
    pub is_dir: bool,
    pub name: String,
    pub seconds: u64,
    pub depth: u32,
}

pub struct MatchIndex {
    match_paths: HashSet<String>,
    match_ancestors: HashSet<String>,
    matched_dirs: HashSet<String>,
    pub has_specs: bool,
}

impl MatchIndex {
    pub fn empty() -> Self {
        Self {
            match_paths: HashSet::new(),
            match_ancestors: HashSet::new(),
            matched_dirs: HashSet::new(),
            has_specs: false,
        }
    }

    pub fn collect(root: &Path, specs: &[MatchSpec]) -> Self {
        if specs.is_empty() {
            return Self::empty();
        }
        let glob_matchers: Vec<Option<GlobMatcher>> = specs
            .iter()
            .map(|s| {
                if is_glob_name(&s.name) {
                    Some(GlobMatcher::new_case_sensitive(&s.name))
                } else {
                    None
                }
            })
            .collect();
        let max_depth = specs
            .iter()
            .map(|s| (s.depth as u64).saturating_add(1))
            .max()
            .unwrap_or(0);
        let mut index = Self {
            match_paths: HashSet::new(),
            match_ancestors: HashSet::new(),
            matched_dirs: HashSet::new(),
            has_specs: true,
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        index.walk(root, "", 1, max_depth, specs, &glob_matchers, now);
        index
    }

    fn walk(
        &mut self,
        dir: &Path,
        prefix: &str,
        level: u64,
        max_depth: u64,
        specs: &[MatchSpec],
        glob_matchers: &[Option<GlobMatcher>],
        now: i64,
    ) {
        if level > max_depth {
            return;
        }
        let rd = match fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(_) => return,
        };
        for item in rd.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let path = item.path();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{}/{}", prefix, name)
            };
            let real_is_dir = fs::symlink_metadata(&path)
                .map(|m| m.file_type().is_dir())
                .unwrap_or(false);
            if real_is_dir && name == ".git" {
                continue;
            }
            let meta = fs::metadata(&path).ok();
            let follows_is_file = meta.as_ref().map(|m| m.is_file()).unwrap_or(false);
            let follows_is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            for (si, spec) in specs.iter().enumerate() {
                if level > (spec.depth as u64).saturating_add(1) {
                    continue;
                }
                let name_match = match &glob_matchers[si] {
                    Some(g) => g.is_match(&name),
                    None => {
                        name == spec.name
                            || (name.len() > spec.name.len()
                                && name.starts_with(&spec.name)
                                && name.as_bytes()[spec.name.len()] == b'.')
                    }
                };
                if !name_match {
                    continue;
                }
                if spec.is_dir {
                    if !follows_is_dir {
                        continue;
                    }
                } else if !follows_is_file {
                    continue;
                }
                if spec.seconds > 0 {
                    let mtime = match fs::symlink_metadata(&path)
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    {
                        Some(d) => d.as_secs() as i64,
                        None => continue,
                    };
                    if now as i128 - mtime as i128 > spec.seconds as i128 {
                        continue;
                    }
                }
                self.match_paths.insert(rel.clone());
                if spec.is_dir {
                    self.matched_dirs.insert(rel.clone());
                }
                let mut ancestor = rel.as_str();
                while let Some(pos) = ancestor.rfind('/') {
                    ancestor = &ancestor[..pos];
                    self.match_ancestors.insert(ancestor.to_string());
                }
            }
            if real_is_dir && level < max_depth {
                self.walk(
                    &path,
                    &rel,
                    level + 1,
                    max_depth,
                    specs,
                    glob_matchers,
                    now,
                );
            }
        }
    }

    pub fn visible(&self, rel: &str) -> bool {
        if !self.has_specs {
            return true;
        }
        if self.match_paths.contains(rel) || self.match_ancestors.contains(rel) {
            return true;
        }
        let mut ancestor = rel;
        while let Some(pos) = ancestor.rfind('/') {
            ancestor = &ancestor[..pos];
            if self.matched_dirs.contains(ancestor) {
                return true;
            }
        }
        false
    }
}

fn is_glob_name(name: &str) -> bool {
    name.chars().any(|c| matches!(c, '*' | '?' | '['))
}

pub fn isolate_add(patterns: &mut Vec<IsolatePattern>, raw: &str) -> bool {
    let raw_lower = ascii_lower(raw);
    let mut added = false;
    for part in raw_lower.split(',') {
        let p = part.trim_matches(|c| c == ' ' || c == '\t');
        if p.is_empty() {
            continue;
        }
        added = true;
        if p == "bin" {
            patterns.push(IsolatePattern::Bin);
        } else if p.chars().any(|c| matches!(c, '*' | '?' | '[')) {
            patterns.push(IsolatePattern::Glob(GlobMatcher::new(p)));
        } else if let Some(rest) = p.strip_prefix('.') {
            let _ = rest;
            patterns.push(IsolatePattern::Glob(GlobMatcher::new(&format!("*{}", p))));
        } else if p.contains('.') {
            patterns.push(IsolatePattern::Glob(GlobMatcher::new(p)));
        } else {
            patterns.push(IsolatePattern::Glob(GlobMatcher::new(p)));
            patterns.push(IsolatePattern::Glob(GlobMatcher::new(&format!("*.{}", p))));
        }
    }
    added
}

pub fn has_bin_pattern(patterns: &[IsolatePattern]) -> bool {
    patterns
        .iter()
        .any(|p| matches!(p, IsolatePattern::Bin | IsolatePattern::BinaryFile))
}

pub fn isolate_match(patterns: &[IsolatePattern], name: &str, path: Option<&Path>) -> bool {
    for pattern in patterns {
        match pattern {
            IsolatePattern::Bin => {
                if bin_name_matches(name, path) {
                    return true;
                }
            }
            IsolatePattern::BinaryFile => {
                if strict_bin_match(name, path) {
                    return true;
                }
            }
            IsolatePattern::Glob(g) => {
                if g.is_match(name) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn bin_match(name: &str, path: Option<&Path>) -> bool {
    bin_name_matches(name, path)
}

fn binary_extension(name: &str) -> bool {
    let lower = ascii_lower(name);
    lower.ends_with(".exe")
        || lower.ends_with(".dll")
        || lower.ends_with(".so")
        || lower.ends_with(".dylib")
        || lower.ends_with(".bin")
        || lower.ends_with(".o")
        || lower.ends_with(".obj")
        || lower.ends_with(".a")
        || lower.ends_with(".lib")
        || lower.ends_with(".class")
        || lower.ends_with(".jar")
        || lower.ends_with(".war")
        || lower.ends_with(".wasm")
        || lower.ends_with(".node")
        || lower.ends_with(".pyd")
        || lower.ends_with(".pyc")
        || lower.ends_with(".pdb")
}

/// Strict binary detection for `-bin`: conventional binary extensions or
/// binary magic bytes, without treating executable scripts as binaries.
fn strict_bin_match(name: &str, path: Option<&Path>) -> bool {
    if binary_extension(name) {
        return true;
    }
    match path {
        Some(p) if !p.as_os_str().is_empty() => has_binary_magic(p),
        _ => false,
    }
}

fn bin_name_matches(name: &str, path: Option<&Path>) -> bool {
    let lower = ascii_lower(name);
    if binary_extension(name) {
        return true;
    }
    if let Some(p) = path {
        if !p.as_os_str().is_empty() {
            if has_binary_magic(p) {
                return true;
            }
            if !lower.contains('.') && is_executable_file(p) {
                return true;
            }
        }
    }
    false
}

/// Detect executable/object binary formats by magic bytes, independent of
/// the host platform and file extension. Covers ELF, Mach-O (thin and
/// universal), PE/COFF, WebAssembly, Java class and ar archives.
pub fn has_binary_magic(path: &Path) -> bool {
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut head = [0u8; 8];
    let n = match f.read(&mut head) {
        Ok(n) => n,
        Err(_) => return false,
    };
    let h = &head[..n];
    if n >= 4 {
        let m4: [u8; 4] = [head[0], head[1], head[2], head[3]];
        if m4 == *b"\x7fELF"
            || m4 == *b"\0asm"
            || m4 == [0xfe, 0xed, 0xfa, 0xce]
            || m4 == [0xce, 0xfa, 0xed, 0xfe]
            || m4 == [0xfe, 0xed, 0xfa, 0xcf]
            || m4 == [0xcf, 0xfa, 0xed, 0xfe]
            || m4 == [0xca, 0xfe, 0xba, 0xbe]
            || m4 == [0xbe, 0xba, 0xfe, 0xca]
        {
            return true;
        }
    }
    if n >= 2 && &head[..2] == b"MZ" {
        return true;
    }
    n >= 8 && h == b"!<arch>\n"
}

#[cfg(not(windows))]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111) != 0,
        Err(_) => false,
    }
}

#[cfg(windows)]
fn is_executable_file(path: &Path) -> bool {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return false,
    };
    if !meta.is_file() {
        return false;
    }
    // MSYS/Git Bash on Windows treats a file without an executable
    // extension as executable when its contents start with a PE header
    // or a script shebang. Match that behaviour for '-is bin'.
    let mut f = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut head = [0u8; 2];
    let n = match f.read(&mut head) {
        Ok(n) => n,
        Err(_) => return false,
    };
    n == 2 && (&head == b"#!" || &head == b"MZ")
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dsa-filter-{}-{}-{}",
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
    fn binary_magic_detection_is_cross_platform() {
        let dir = temp_dir("magic");
        let cases: &[(&str, &[u8])] = &[
            ("elf.out", b"\x7fELF\x02\x01\x01\x00"),
            ("macho.dat", &[0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0]),
            ("macho32.bin2", &[0xfe, 0xed, 0xfa, 0xce, 0, 0, 0, 0]),
            ("fat.mac", &[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 0]),
            ("pe.dll2", b"MZ\x90\x00\x03\x00\x00\x00"),
            ("mod.wasm2", b"\0asm\x01\x00\x00\x00"),
            ("lib.a2", b"!<arch>\n"),
            ("class.xyz", &[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 52]),
        ];
        for (name, bytes) in cases {
            let p = dir.join(name);
            fs::write(&p, bytes).unwrap();
            assert!(bin_match(name, Some(&p)), "should detect {} as binary", name);
        }
        let txt = dir.join("notes.xyz");
        fs::write(&txt, b"just some text\n").unwrap();
        assert!(!bin_match("notes.xyz", Some(&txt)));
        let ext = dir.join("anything.o");
        fs::write(&ext, b"whatever").unwrap();
        assert!(bin_match("anything.o", Some(&ext)));
        let _ = fs::remove_dir_all(&dir);
    }
}
