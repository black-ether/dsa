use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use tokei::{Config, LanguageType, Languages};

use crate::filter::MatchIndex;
use crate::util::ascii_lower;
use crate::Options;

const DOC_EXTS: &[&str] = &[
    "md", "markdown", "mdx", "rst", "adoc", "asciidoc", "txt", "text", "org", "tex",
];

const TEST_DIRS: &[&str] = &[
    "test", "tests", "__test__", "__tests__", "spec", "specs", "testing",
];

fn path_components(lower: &str) -> Vec<&str> {
    lower.split('/').filter(|p| !p.is_empty()).collect()
}

fn is_doc_path(rel: &str) -> bool {
    let lower = ascii_lower(rel);
    let parts = path_components(&lower);
    if parts
        .iter()
        .take(parts.len().saturating_sub(1))
        .any(|p| matches!(*p, "doc" | "docs" | "documentation"))
    {
        return true;
    }
    let name = parts.last().copied().unwrap_or("");
    if let Some(pos) = name.rfind('.') {
        let ext = &name[pos + 1..];
        if DOC_EXTS.contains(&ext) {
            return true;
        }
    }
    let stem = name.rsplit('/').next().unwrap_or(name);
    stem.starts_with("readme")
        || stem.starts_with("changelog")
        || stem.starts_with("license")
        || stem.starts_with("contributing")
        || stem.starts_with("code_of_conduct")
}

fn has_md_txt_extension(rel: &str) -> bool {
    let lower = ascii_lower(rel);
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    match name.rfind('.') {
        Some(pos) if pos > 0 => matches!(&name[pos + 1..], "md" | "txt"),
        _ => false,
    }
}

fn is_test_dir_name(part: &str) -> bool {
    TEST_DIRS.contains(&part)
        || part.ends_with("_test")
        || part.ends_with("_tests")
        || part.ends_with("-test")
        || part.ends_with("-tests")
        || part.starts_with("test_")
        || part.starts_with("test-")
}

fn is_test_path(rel: &str) -> bool {
    let lower = ascii_lower(rel);
    let parts = path_components(&lower);
    if parts
        .iter()
        .take(parts.len().saturating_sub(1))
        .any(|p| is_test_dir_name(p))
    {
        return true;
    }
    let name = parts.last().copied().unwrap_or("");
    if name.starts_with("test_") || name.starts_with("test-") {
        return true;
    }
    let lower_stem = match name.rfind('.') {
        Some(pos) if pos > 0 => &name[..pos],
        _ => name,
    };
    if matches!(lower_stem, "test" | "tests" | "spec" | "specs")
        || lower_stem.ends_with("_test")
        || lower_stem.ends_with("_tests")
        || lower_stem.ends_with("-test")
        || lower_stem.ends_with("-tests")
        || name.contains(".test.")
        || name.contains(".spec.")
    {
        return true;
    }
    let raw_name = rel.rsplit('/').next().unwrap_or(rel);
    let stem = match raw_name.rfind('.') {
        Some(pos) if pos > 0 => &raw_name[..pos],
        _ => raw_name,
    };
    stem.ends_with("Test")
        || stem.ends_with("Tests")
        || stem.ends_with("Spec")
        || stem.ends_with("Specs")
}

// ---------------------------------------------------------------------------
// Rust inline `#[cfg(test)]` module detection
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum RustMode {
    Normal,
    LineComment,
    BlockComment(usize),
    String,
    RawString(usize),
}

struct RustScan {
    masked: Vec<u8>,
    comment_only: Vec<bool>,
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Match a raw string opener at `i`: `r"`, `r#"..."#`, `br"`, `cr"`, etc.
/// Returns `(offset_after_opening_quote, number_of_hashes)`.
fn raw_string_start(text: &[u8], i: usize) -> Option<(usize, usize)> {
    if i > 0 && is_ident_byte(text[i - 1]) {
        return None;
    }
    let n = text.len();
    let mut j = i;
    match text.get(j)? {
        b'r' => j += 1,
        b'b' | b'c' if j + 1 < n && text[j + 1] == b'r' => j += 2,
        _ => return None,
    }
    let mut hashes = 0usize;
    while j < n && text[j] == b'#' {
        hashes += 1;
        j += 1;
    }
    if j < n && text[j] == b'"' {
        Some((j + 1, hashes))
    } else {
        None
    }
}

/// End offset of a char literal starting at `i` (the opening quote), or
/// `None` when the apostrophe is a lifetime or otherwise not a closed literal.
fn char_literal_end(text: &[u8], i: usize) -> Option<usize> {
    let n = text.len();
    let mut j = i + 1;
    if j >= n || text[j] == b'\n' || text[j] == b'\r' {
        return None;
    }
    if text[j] == b'\\' {
        j += 1;
        if j >= n {
            return None;
        }
        match text[j] {
            b'x' => {
                j += 1;
                let mut digits = 0;
                while j < n && digits < 2 && text[j].is_ascii_hexdigit() {
                    j += 1;
                    digits += 1;
                }
            }
            b'u' => {
                j += 1;
                if j < n && text[j] == b'{' {
                    j += 1;
                    while j < n && text[j] != b'}' && text[j] != b'\n' {
                        j += 1;
                    }
                    if j < n && text[j] == b'}' {
                        j += 1;
                    }
                }
            }
            _ => j += 1,
        }
    } else {
        let b = text[j];
        let width = if b < 0x80 {
            1
        } else if b & 0xE0 == 0xC0 {
            2
        } else if b & 0xF0 == 0xE0 {
            3
        } else if b & 0xF8 == 0xF0 {
            4
        } else {
            1
        };
        j += width;
        if j > n {
            return None;
        }
    }
    if j < n && text[j] == b'\'' {
        Some(j + 1)
    } else {
        None
    }
}

/// Lexically mask comments, strings and char literals so code scanning sees
/// only real Rust tokens, while recording which physical lines are comment-only.
fn scan_rust(text: &[u8]) -> RustScan {
    let n = text.len();
    let mut masked = vec![b' '; n];
    let mut comment_only: Vec<bool> = Vec::new();
    let mut code = false;
    let mut comment = false;
    let mut mode = RustMode::Normal;
    let mut i = 0usize;

    while i < n {
        let b = text[i];
        if b == b'\n' {
            comment_only.push(comment && !code);
            masked[i] = b'\n';
            i += 1;
            match mode {
                RustMode::LineComment => {
                    mode = RustMode::Normal;
                    code = false;
                    comment = false;
                }
                RustMode::BlockComment(_) => {
                    code = false;
                    comment = true;
                }
                RustMode::String | RustMode::RawString(_) => {
                    code = true;
                    comment = false;
                }
                RustMode::Normal => {
                    code = false;
                    comment = false;
                }
            }
            continue;
        }
        match mode {
            RustMode::Normal => {
                if b == b'/' && i + 1 < n && text[i + 1] == b'/' {
                    mode = RustMode::LineComment;
                    comment = true;
                    masked[i] = b' ';
                    masked[i + 1] = b' ';
                    i += 2;
                    continue;
                }
                if b == b'/' && i + 1 < n && text[i + 1] == b'*' {
                    mode = RustMode::BlockComment(1);
                    comment = true;
                    masked[i] = b' ';
                    masked[i + 1] = b' ';
                    i += 2;
                    continue;
                }
                if let Some((after, hashes)) = raw_string_start(text, i) {
                    code = true;
                    for k in i..after {
                        masked[k] = b' ';
                    }
                    mode = RustMode::RawString(hashes);
                    i = after;
                    continue;
                }
                if b == b'"'
                    || ((b == b'b' || b == b'c')
                        && i + 1 < n
                        && text[i + 1] == b'"')
                {
                    code = true;
                    if b != b'"' {
                        masked[i] = b' ';
                        i += 1;
                    }
                    masked[i] = b' ';
                    i += 1;
                    mode = RustMode::String;
                    continue;
                }
                if b == b'\'' {
                    if let Some(end) = char_literal_end(text, i) {
                        code = true;
                        for k in i..end {
                            masked[k] = if text[k] == b'\n' { b'\n' } else { b' ' };
                        }
                        i = end;
                        continue;
                    }
                    code = true;
                    masked[i] = b'\'';
                    i += 1;
                    continue;
                }
                if b != b' ' && b != b'\t' && b != b'\r' {
                    code = true;
                }
                masked[i] = if b == b'\r' { b' ' } else { b };
                i += 1;
            }
            RustMode::LineComment => {
                comment = true;
                masked[i] = b' ';
                i += 1;
            }
            RustMode::BlockComment(depth) => {
                if b == b'/' && i + 1 < n && text[i + 1] == b'*' {
                    mode = RustMode::BlockComment(depth + 1);
                    masked[i] = b' ';
                    masked[i + 1] = b' ';
                    i += 2;
                } else if b == b'*' && i + 1 < n && text[i + 1] == b'/' {
                    masked[i] = b' ';
                    masked[i + 1] = b' ';
                    i += 2;
                    if depth == 1 {
                        mode = RustMode::Normal;
                    } else {
                        mode = RustMode::BlockComment(depth - 1);
                    }
                } else {
                    masked[i] = b' ';
                    i += 1;
                }
            }
            RustMode::String => {
                if b == b'\\' {
                    masked[i] = b' ';
                    if i + 1 < n {
                        if text[i + 1] == b'\n' {
                            i += 1;
                        } else {
                            masked[i + 1] = b' ';
                            i += 2;
                        }
                    } else {
                        i += 1;
                    }
                } else if b == b'"' {
                    masked[i] = b' ';
                    i += 1;
                    mode = RustMode::Normal;
                } else {
                    masked[i] = b' ';
                    i += 1;
                }
            }
            RustMode::RawString(hashes) => {
                if b == b'"' && i + 1 + hashes <= n {
                    let mut closing = true;
                    for k in 0..hashes {
                        if text[i + 1 + k] != b'#' {
                            closing = false;
                            break;
                        }
                    }
                    if closing {
                        for k in 0..(1 + hashes) {
                            masked[i + k] = b' ';
                        }
                        i += 1 + hashes;
                        mode = RustMode::Normal;
                        continue;
                    }
                }
                masked[i] = b' ';
                i += 1;
            }
        }
    }
    if n > 0 && text[n - 1] != b'\n' {
        comment_only.push(comment && !code);
    }
    RustScan {
        masked,
        comment_only,
    }
}

fn line_starts(text: &[u8]) -> Vec<usize> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut starts = vec![0usize];
    for (i, &b) in text.iter().enumerate() {
        if b == b'\n' && i + 1 < text.len() {
            starts.push(i + 1);
        }
    }
    starts
}

fn trim_line(mut slice: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = slice.split_first() {
        if first == b' ' || first == b'\t' || first == b'\r' {
            slice = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = slice.split_last() {
        if last == b' ' || last == b'\t' || last == b'\r' {
            slice = rest;
        } else {
            break;
        }
    }
    slice
}

fn skip_ascii_ws(bytes: &[u8], mut idx: usize) -> usize {
    while idx < bytes.len()
        && matches!(bytes[idx], b' ' | b'\t' | b'\r' | b'\n')
    {
        idx += 1;
    }
    idx
}

fn line_slice<'a>(masked: &'a [u8], starts: &[usize], line: usize) -> &'a [u8] {
    let start = starts[line];
    let end = if line + 1 < starts.len() {
        starts[line + 1].saturating_sub(1)
    } else {
        masked.len()
    };
    &masked[start..end.max(start)]
}

fn line_of_offset(starts: &[usize], offset: usize) -> usize {
    starts.partition_point(|&s| s <= offset).saturating_sub(1)
}

/// Find inclusive line ranges for `#[cfg(test)] mod ... { ... }` blocks and
/// `#[cfg(test)] mod ...;` declarations in masked Rust code.
fn cfg_test_module_spans(masked: &[u8], starts: &[usize]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let attr = b"#[cfg(test)]";
    let mut li = 0usize;
    while li < starts.len() {
        let line = line_slice(masked, starts, li);
        let trimmed = trim_line(line);
        if !trimmed.starts_with(attr) {
            li += 1;
            continue;
        }
        let mut lead = 0usize;
        while lead < line.len()
            && matches!(line[lead], b' ' | b'\t' | b'\r')
        {
            lead += 1;
        }
        let after_attr = lead + attr.len();
        let remainder = trim_line(&line[after_attr.min(line.len())..]);

        let (cand_line, cand_start, item_slice) = if remainder.is_empty() {
            let mut j = li + 1;
            while j < starts.len() {
                let candidate = trim_line(line_slice(masked, starts, j));
                if candidate.is_empty()
                    || (candidate.starts_with(b"#[")
                        && !candidate.starts_with(attr))
                {
                    j += 1;
                    continue;
                }
                break;
            }
            if j >= starts.len() {
                li += 1;
                continue;
            }
            let raw_line = line_slice(masked, starts, j);
            let mut cstart = 0usize;
            while cstart < raw_line.len()
                && matches!(raw_line[cstart], b' ' | b'\t' | b'\r')
            {
                cstart += 1;
            }
            (j, starts[j] + cstart, &masked[starts[j] + cstart..starts[j] + raw_line.len()])
        } else {
            let base = starts[li] + after_attr;
            let mut skip = 0usize;
            let rest = &masked[base..starts[li] + line.len()];
            while skip < rest.len()
                && matches!(rest[skip], b' ' | b'\t' | b'\r')
            {
                skip += 1;
            }
            (li, base + skip, &masked[base + skip..starts[li] + line.len()])
        };

        let mut idx = 0usize;
        if item_slice.starts_with(b"pub") && {
            let after_pub = item_slice.get(3).copied();
            after_pub.is_none()
                || after_pub == Some(b' ')
                || after_pub == Some(b'\t')
                || after_pub == Some(b'(')
        } {
            idx = 3;
            if item_slice.get(idx) == Some(&b'(') {
                idx += 1;
                while idx < item_slice.len() && item_slice[idx] != b')' {
                    idx += 1;
                }
                if idx < item_slice.len() {
                    idx += 1;
                }
            }
            idx = skip_ascii_ws(item_slice, idx);
        }
        if !item_slice[idx..].starts_with(b"mod") {
            li += 1;
            continue;
        }
        idx += 3;
        if idx < item_slice.len() && is_ident_byte(item_slice[idx]) {
            li += 1;
            continue;
        }
        idx = skip_ascii_ws(item_slice, idx);
        if idx >= item_slice.len() || !is_ident_byte(item_slice[idx]) {
            li += 1;
            continue;
        }
        while idx < item_slice.len() && is_ident_byte(item_slice[idx]) {
            idx += 1;
        }
        idx = skip_ascii_ws(item_slice, idx);
        if item_slice.get(idx) == Some(&b';') {
            spans.push((li, cand_line));
            li = cand_line + 1;
            continue;
        }
        if item_slice.get(idx) != Some(&b'{') {
            li += 1;
            continue;
        }
        let open_abs = cand_start + idx;
        let mut depth = 0i32;
        let mut close_abs = None;
        let mut k = open_abs;
        while k < masked.len() {
            match masked[k] {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        close_abs = Some(k);
                        break;
                    }
                }
                _ => {}
            }
            k += 1;
        }
        if let Some(close) = close_abs {
            let close_line = line_of_offset(starts, close);
            spans.push((li, close_line));
            li = close_line + 1;
        } else {
            li += 1;
        }
    }
    spans
}

fn rust_inline_test_non_comment(path: &Path, non_comment_total: u64) -> u64 {
    let text = match fs::read(path) {
        Ok(t) => t,
        Err(_) => return 0,
    };
    if !text.windows(4).any(|w| w == b"test") {
        return 0;
    }
    let scan = scan_rust(&text);
    let starts = line_starts(&text);
    if starts.is_empty() {
        return 0;
    }
    let spans = cfg_test_module_spans(&scan.masked, &starts);
    if spans.is_empty() {
        return 0;
    }
    let mut raw_lines = 0u64;
    let mut comment_lines = 0u64;
    for (start, end) in spans {
        if start >= starts.len() {
            continue;
        }
        let last = end.min(starts.len() - 1);
        for line in start..=last {
            raw_lines += 1;
            if scan.comment_only.get(line).copied().unwrap_or(false) {
                comment_lines += 1;
            }
        }
    }
    raw_lines
        .saturating_sub(comment_lines)
        .min(non_comment_total)
}

fn percent(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 * 100.0 / total as f64
    }
}

pub struct SummaryStats {
    pub production: u64,
    pub tests: u64,
    pub docs: u64,
    pub comments: u64,
    pub total: u64,
}

pub fn compute(
    opts: &Options,
    canonical: &Path,
    matches: &MatchIndex,
) -> SummaryStats {
    let config = Config {
        hidden: Some(opts.show_hidden),
        no_ignore: Some(opts.show_hidden),
        ..Config::default()
    };
    let has_list_filters = !opts.isolate_patterns.is_empty()
        || opts.auto_filter
        || !opts.match_specs.is_empty()
        || !opts.excluded_file_regexes.is_empty()
        || !opts.excluded_dir_globs.is_empty()
        || !opts.excluded_dir_regexes.is_empty();
    let allowed: Option<HashSet<String>> = if has_list_filters {
        Some(
            crate::compact::selected_paths(opts, canonical, matches)
                .into_iter()
                .collect(),
        )
    } else {
        None
    };
    let mut languages = Languages::new();
    languages.get_statistics(&[canonical], &[".git"], &config);

    let mut production = 0u64;
    let mut tests = 0u64;
    let mut docs = 0u64;
    let mut comments = 0u64;

    for (language_type, lang) in &languages {
        for report in &lang.reports {
            let rel = report
                .name
                .strip_prefix(canonical)
                .unwrap_or(&report.name)
                .to_string_lossy()
                .replace('\\', "/");
            if let Some(ref allowed) = allowed {
                if !allowed.contains(&rel) {
                    continue;
                }
            }
            let stats = report.stats.clone().summarise();
            let lines = stats.lines() as u64;
            if is_doc_path(&rel) {
                if !opts.auto_filter || has_md_txt_extension(&rel) {
                    docs += lines;
                }
                continue;
            }
            let file_comments = stats.comments as u64;
            comments += file_comments;
            let non_comment = lines.saturating_sub(file_comments);
            if is_test_path(&rel) {
                tests += non_comment;
            } else if *language_type == LanguageType::Rust {
                let inline_tests =
                    rust_inline_test_non_comment(&report.name, non_comment);
                tests += inline_tests;
                production += non_comment.saturating_sub(inline_tests);
            } else {
                production += non_comment;
            }
        }
    }
    let total = production + tests + docs + comments;
    SummaryStats {
        production,
        tests,
        docs,
        comments,
        total,
    }
}

pub fn write_json(stats: &SummaryStats, out: &mut dyn Write) -> io::Result<()> {
    write!(
        out,
        "{{\"Production\":{},\"ProductionPercent\":{:.1},\"Tests\":{},\"TestsPercent\":{:.1},\"Docs\":{},\"DocsPercent\":{:.1},\"Comments\":{},\"CommentsPercent\":{:.1},\"Total\":{}}}",
        stats.production,
        percent(stats.production, stats.total),
        stats.tests,
        percent(stats.tests, stats.total),
        stats.docs,
        percent(stats.docs, stats.total),
        stats.comments,
        percent(stats.comments, stats.total),
        stats.total
    )
}

pub fn render(
    opts: &Options,
    canonical: &Path,
    matches: &MatchIndex,
    out: &mut dyn Write,
) -> io::Result<()> {
    let stats = compute(opts, canonical, matches);
    let p = |n| percent(n, stats.total);
    writeln!(
        out,
        "production {} ({:.1}%)  tests {} ({:.1}%)  docs {} ({:.1}%)  comments {} ({:.1}%)",
        stats.production,
        p(stats.production),
        stats.tests,
        p(stats.tests),
        stats.docs,
        p(stats.docs),
        stats.comments,
        p(stats.comments)
    )?;
    writeln!(out, "total {}", stats.total)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_and_test_path_classification() {
        assert!(is_doc_path("README.md"));
        assert!(is_doc_path("docs/guide.rs"));
        assert!(is_doc_path("notes.txt"));
        assert!(!is_doc_path("src/main.rs"));
        assert!(is_test_path("tests/integration.rs"));
        assert!(is_test_path("src/lib_test.go"));
        assert!(is_test_path("web/app.test.ts"));
        assert!(is_test_path("pkg/FooTest.java"));
        assert!(is_test_path("src/app/automatic_tabs_tests.rs"));
        assert!(is_test_path("src/context/tests.rs"));
        assert!(is_test_path("src/app/ipc_integration_tests/attach.rs"));
        assert!(is_test_path("src/test_support.rs"));
        assert!(is_test_path("web/app.spec.tsx"));
        assert!(is_test_path("pkg/FooTests.cs"));
        assert!(!is_test_path("src/latest.rs"));
        assert!(!is_test_path("src/contest.rs"));
        assert!(!is_test_path("src/main.rs"));
    }

    #[test]
    fn rust_inline_test_spans_handle_strings_comments_and_declarations() {
        let src = br##"fn prod() {}
#[cfg(test)]
mod tests {
    const S: &str = "}";
    const R: &str = r#"}"#;
    const C: char = '}';
    // }
    /* } /* nested } */ */
    #[test]
    fn works() {}
}
fn after() {}
#[cfg(test)]
mod file_tests;
#[cfg(test)]
mod helper {
    const X: u8 = 1;
}
"##;
        let scan = scan_rust(src);
        let starts = line_starts(src);
        assert_eq!(scan.comment_only.len(), starts.len());
        assert!(scan.comment_only[6], "line comment line");
        assert!(scan.comment_only[7], "nested block comment line");
        assert!(!scan.comment_only[8], "test attribute is code");
        let spans = cfg_test_module_spans(&scan.masked, &starts);
        assert_eq!(spans, vec![(1, 10), (12, 13), (14, 17)]);
    }

    #[test]
    fn rust_inline_detection_ignores_attributes_in_strings_and_comments() {
        let src = br##"const S: &str = "#[cfg(test)] mod fake {";
// #[cfg(test)]
// mod fake {
/* #[cfg(test)] mod fake { } */
fn main() {}
"##;
        let scan = scan_rust(src);
        let starts = line_starts(src);
        assert!(cfg_test_module_spans(&scan.masked, &starts).is_empty());
    }
}
