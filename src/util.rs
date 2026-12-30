use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Lowercase ASCII letters only, matching Bash `${var,,}` under LC_ALL=C.
pub fn ascii_lower(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}

/// Convert a path-like environment value or argument into a native PathBuf.
/// On Windows, Git Bash / MSYS sometimes hands us POSIX paths.
pub fn env_path(os: &OsStr) -> PathBuf {
    #[cfg(windows)]
    {
        let s = os.to_string_lossy();
        if let Some(rest) = s.strip_prefix("/cygdrive/") {
            let mut chars = rest.chars();
            if let (Some(drive), Some('/')) = (chars.next(), chars.next()) {
                let tail: String = chars.collect();
                return PathBuf::from(format!("{}:/{}", drive, tail));
            }
        }
        let bytes = s.as_bytes();
        if bytes.len() >= 2 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() {
            if bytes.len() == 2 || bytes[2] == b'/' {
                let drive = bytes[1] as char;
                let tail = if bytes.len() > 3 { &s[3..] } else { "" };
                return PathBuf::from(format!("{}:/{}", drive, tail));
            }
        }
        PathBuf::from(os)
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(os)
    }
}

pub fn env_is_absolute(os: &OsStr) -> bool {
    let s = os.to_string_lossy();
    if s.starts_with('/') {
        return true;
    }
    #[cfg(windows)]
    {
        let bytes = s.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && (bytes[2] == b'/' || bytes[2] == b'\\')
        {
            return true;
        }
        if s.starts_with("\\\\") {
            return true;
        }
    }
    #[cfg(not(windows))]
    {
        let _ = s;
    }
    false
}

/// Absolute path rendered with forward slashes; strips Windows \\?\ prefix.
pub fn posix_display(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[allow(unused_mut)]
    let mut s = raw.into_owned();
    #[cfg(windows)]
    {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            s = format!("//{}", rest.replace('\\', "/"));
        } else if let Some(rest) = s.strip_prefix(r"\\?\") {
            s = rest.replace('\\', "/");
        } else {
            s = s.replace('\\', "/");
        }
    }
    s
}

pub fn join_posix(base: &str, rel: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if rel.is_empty() {
        return if trimmed.is_empty() { "/".to_string() } else { trimmed.to_string() };
    }
    format!("{}/{}", trimmed, rel)
}

/// Approximate Bash printf %q in the C locale (enough for dsa's error wording).
pub fn bash_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    let bytes = s.as_bytes();
    let needs_dollar = bytes
        .iter()
        .any(|&b| b < 0x20 || b == 0x7f || b >= 0x80);
    if needs_dollar {
        let mut out = String::from("$'");
        for &b in bytes {
            match b {
                b'\n' => out.push_str("\\n"),
                b'\t' => out.push_str("\\t"),
                b'\r' => out.push_str("\\r"),
                b'\\' => out.push_str("\\\\"),
                b'\'' => out.push_str("\\'"),
                0x20..=0x7e => out.push(b as char),
                _ => out.push_str(&format!("\\{:03o}", b)),
            }
        }
        out.push('\'');
        return out;
    }
    let mut out = String::new();
    for ch in s.chars() {
        let safe = ch.is_ascii_alphanumeric()
            || matches!(ch, '_' | '.' | '/' | '-' | '#' | '=' | ':' | '@' | '%' | '+' | '~');
        if safe {
            out.push(ch);
        } else {
            out.push('\\');
            out.push(ch);
        }
    }
    out
}

pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if (c as u32) <= 0x1f || (c as u32) == 0x7f => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn has_control(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f)
}

pub fn display_name(s: &str) -> String {
    if has_control(s) {
        bash_quote(s)
    } else {
        s.to_string()
    }
}

/// GNU `sort -f` in LC_ALL=C folds lowercase to uppercase; ties use raw bytes.
pub fn fold_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn fold(b: u8) -> u8 {
        if b.is_ascii_lowercase() {
            b - 32
        } else {
            b
        }
    }
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let common = ab.len().min(bb.len());
    for i in 0..common {
        let fa = fold(ab[i]);
        let fb = fold(bb[i]);
        if fa != fb {
            return fa.cmp(&fb);
        }
    }
    match ab.len().cmp(&bb.len()) {
        std::cmp::Ordering::Equal => ab.cmp(bb),
        other => other,
    }
}

/// Reserved for the compact column grid (slice S2); keeps the settled
/// unicode-width dependency wired in from the start.
#[allow(dead_code)]
pub fn text_width(s: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(s)
}
