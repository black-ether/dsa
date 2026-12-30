use std::collections::HashSet;
use std::io::{self, Write};
use std::path::Path;

use tokei::{Config, Languages};

use crate::filter::MatchIndex;
use crate::util::{ascii_lower, display_name};
use crate::Options;

const DOC_EXTS: &[&str] = &[
    "md", "markdown", "mdx", "rst", "adoc", "asciidoc", "txt", "text", "org", "tex",
];

const TEST_DIRS: &[&str] = &[
    "test", "tests", "__tests__", "spec", "specs", "testing",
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

fn is_test_path(rel: &str) -> bool {
    let lower = ascii_lower(rel);
    let parts = path_components(&lower);
    if parts
        .iter()
        .take(parts.len().saturating_sub(1))
        .any(|p| TEST_DIRS.contains(p))
    {
        return true;
    }
    let name = parts.last().copied().unwrap_or("");
    if name.starts_with("test_")
        || name.starts_with("test-")
        || name.contains("_test.")
        || name.contains("-test.")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_spec.")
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

    for (_language, lang) in &languages {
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
                docs += lines;
                continue;
            }
            let file_comments = stats.comments as u64;
            comments += file_comments;
            let non_comment = lines.saturating_sub(file_comments);
            if is_test_path(&rel) {
                tests += non_comment;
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
    let root_name = canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let shown = if root_name.is_empty() {
        ".".to_string()
    } else {
        display_name(&root_name)
    };
    writeln!(out, "\nSummary: {}/", shown)?;
    writeln!(
        out,
        "  {:<11}{:>9} lines ({:>5.1}%)",
        "production",
        stats.production,
        percent(stats.production, stats.total)
    )?;
    writeln!(
        out,
        "  {:<11}{:>9} lines ({:>5.1}%)",
        "tests",
        stats.tests,
        percent(stats.tests, stats.total)
    )?;
    writeln!(
        out,
        "  {:<11}{:>9} lines ({:>5.1}%)",
        "docs",
        stats.docs,
        percent(stats.docs, stats.total)
    )?;
    writeln!(
        out,
        "  {:<11}{:>9} lines ({:>5.1}%)",
        "comments",
        stats.comments,
        percent(stats.comments, stats.total)
    )?;
    writeln!(out, "  {:<11}{:>9} lines", "total", stats.total)?;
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
        assert!(!is_test_path("src/latest.rs"));
        assert!(!is_test_path("src/main.rs"));
    }
}
