use std::collections::HashMap;
use std::path::Path;

use tokei::{Config, Languages};

/// Binary search roots for a detected project type. Relative paths use `/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BinScope {
    pub language: &'static str,
    pub dirs: &'static [&'static str],
}

/// Choose the dominant language by tokei's line counts and map it to
/// conventional binary output directories. Returns `None` when the
/// project language has no hardcoded layout, in which case `-bin` falls
/// back to scanning the repository.
pub fn detect_bin_scope(root: &Path, show_hidden: bool) -> Option<BinScope> {
    let config = Config {
        hidden: Some(show_hidden),
        no_ignore: Some(show_hidden),
        ..Config::default()
    };
    let mut languages = Languages::new();
    languages.get_statistics(&[root], &[".git"], &config);

    let mut best: Option<(&'static str, u64)> = None;
    for (language_type, language) in &languages {
        let lines = language.summarise().lines() as u64;
        if lines == 0 {
            continue;
        }
        if best.map(|(_, best_lines)| lines > best_lines).unwrap_or(true) {
            best = Some((language_type.name(), lines));
        }
    }
    let (language, _) = best?;
    let dirs = dirs_for_language(language)?;
    Some(BinScope { language, dirs })
}


const SOURCE_EXTS: &[&str] = &[
    "go", "py", "pyi", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "rs", "rb",
    "c", "h", "cc", "cpp", "cxx", "hpp", "hh", "java", "swift", "dart", "sh", "bash",
    "zsh", "fish", "bats", "kt", "kts", "cs", "php", "lua", "scala", "sc", "ex", "exs",
    "erl", "hrl", "hs", "ml", "mli", "clj", "cljs", "cljc", "fs", "fsx", "groovy",
    "gradle", "pl", "pm", "r", "jl", "zig", "nim", "v", "sol", "cue", "m", "mm", "asm",
    "s", "vue", "svelte", "sql",
];

/// Pick the source extension with the largest tokei line share, ignoring
/// .txt and .md documentation files.
pub fn detect_source_ext(root: &Path, show_hidden: bool) -> Option<String> {
    let config = Config {
        hidden: Some(show_hidden),
        no_ignore: Some(show_hidden),
        ..Config::default()
    };
    let mut languages = Languages::new();
    languages.get_statistics(&[root], &[".git"], &config);
    let mut lines_by_ext: HashMap<String, u64> = HashMap::new();
    for language in languages.values() {
        for report in &language.reports {
            let ext = report
                .name
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            if ext.is_empty() || ext == "txt" || ext == "md" || !SOURCE_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let lines = report.stats.summarise().lines() as u64;
            if lines == 0 {
                continue;
            }
            *lines_by_ext.entry(ext).or_insert(0) += lines;
        }
    }
    lines_by_ext
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(ext, _)| ext)
}

fn dirs_for_language(language: &str) -> Option<&'static [&'static str]> {
    Some(match language {
        "Rust" => &["target/release"],
        "Go" => &["bin", "dist", "build"],
        "Zig" => &["zig-out/bin"],
        "C" | "C++" | "C Header" | "C++ Header" | "Assembly" | "Arduino C++" => {
            &["build", "bin", "dist", "out"]
        }
        "Swift" => &[".build/release"],
        "C#" | "F#" => &["bin/Release", "bin/Debug", "bin"],
        "Java" | "Kotlin" | "Scala" | "Groovy" => &["build/libs", "target"],
        "Python"
        | "Ruby"
        | "PHP"
        | "JavaScript"
        | "TypeScript"
        | "JavaScript JSX"
        | "TypeScript Typings"
        | "Vue"
        | "Svelte" => &["dist", "build", "bin"],
        "Elixir" | "Erlang" => &["_build/prod", "_build/dev", "_build"],
        "Dart" => &["build"],
        "OCaml" => &["_build/default"],
        _ => return None,
    })
}

fn path_eq_or_child(path: &str, dir: &str) -> bool {
    path == dir
        || (path.len() > dir.len()
            && path.starts_with(dir)
            && path.as_bytes().get(dir.len()) == Some(&b'/'))
}

/// True when `rel` is inside a configured binary directory.
pub fn file_in_scope(scope: Option<&BinScope>, rel: &str) -> bool {
    match scope {
        None => true,
        Some(scope) => scope
            .dirs
            .iter()
            .any(|dir| path_eq_or_child(rel, dir)),
    }
}

/// True when `rel` is inside, equal to, or an ancestor of a configured
/// binary directory (so the tree can reach the binaries).
pub fn path_in_scope(scope: Option<&BinScope>, rel: &str) -> bool {
    match scope {
        None => true,
        Some(scope) => scope.dirs.iter().any(|dir| {
            path_eq_or_child(rel, dir) || path_eq_or_child(dir, rel)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dsa-project-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn dominant_language_selects_layout_and_scope_checks_paths() {
        let dir = temp_dir("rust");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        fs::write(dir.join("README.md"), "# title\n").unwrap();
        let scope = detect_bin_scope(&dir, false).expect("rust scope");
        assert_eq!(scope.language, "Rust");
        assert_eq!(scope.dirs, &["target/release"]);
        assert!(path_in_scope(Some(&scope), "target"));
        assert!(path_in_scope(Some(&scope), "target/release"));
        assert!(!path_in_scope(Some(&scope), "target/debug"));
        assert!(file_in_scope(Some(&scope), "target/release/dsa.exe"));
        assert!(!file_in_scope(Some(&scope), "tests/fixtures/app.exe"));
        assert!(file_in_scope(None, "anything/anywhere"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dominant_language_is_maximum_line_share_and_unknown_falls_back() {
        let dir = temp_dir("rust-vs-go");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(dir.join("src/main.go"), "package main\nfunc main() {}\nfunc x() {}\n").unwrap();
        let scope = detect_bin_scope(&dir, false).expect("go scope");
        assert_eq!(scope.language, "Go");
        assert_eq!(scope.dirs, &["bin", "dist", "build"]);
        let _ = fs::remove_dir_all(&dir);

        let empty = temp_dir("unknown");
        fs::write(empty.join("notes.md"), "# notes\n").unwrap();
        assert!(detect_bin_scope(&empty, false).is_none());
        let _ = fs::remove_dir_all(&empty);
    }

    #[test]
    fn source_extension_uses_highest_source_line_share_excluding_md_txt() {
        let dir = temp_dir("source-ext");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(
            dir.join("src/app.go"),
            "package main\nfunc main() {}\nfunc a() {}\nfunc b() {}\n",
        )
        .unwrap();
        fs::write(dir.join("README.md"), "# title\n".repeat(100)).unwrap();
        fs::write(dir.join("notes.txt"), "note\n".repeat(100)).unwrap();
        assert_eq!(detect_source_ext(&dir, false).as_deref(), Some("go"));
        let _ = fs::remove_dir_all(&dir);
    }
}
