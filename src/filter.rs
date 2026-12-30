use std::collections::HashSet;
use std::fs;
#[cfg(windows)]
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::glob::GlobMatcher;
use crate::util::ascii_lower;

pub enum IsolatePattern {
    Bin,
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
        .any(|p| matches!(p, IsolatePattern::Bin))
}

pub fn isolate_match(patterns: &[IsolatePattern], name: &str, path: Option<&Path>) -> bool {
    for pattern in patterns {
        match pattern {
            IsolatePattern::Bin => {
                if bin_name_matches(name, path) {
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

fn bin_name_matches(name: &str, path: Option<&Path>) -> bool {
    let lower = ascii_lower(name);
    if lower.ends_with(".exe")
        || lower.ends_with(".dll")
        || lower.ends_with(".so")
        || lower.ends_with(".dylib")
        || lower.ends_with(".bin")
    {
        return true;
    }
    if lower.contains('.') {
        return false;
    }
    match path {
        Some(p) if !p.as_os_str().is_empty() => is_executable_file(p),
        _ => false,
    }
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
