use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "dsa-features-{}-{}-{}-{}",
            tag,
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_in(dir: &Path, args: &[&str]) -> (i32, Vec<u8>, Vec<u8>) {
    let out = Command::new(env!("CARGO_BIN_EXE_dsa"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("COLUMNS", "100")
        .env("LC_ALL", "C.UTF-8")
        .env("TERM", "dumb")
        .output()
        .expect("run dsa");
    (
        out.status.code().unwrap_or(-1),
        out.stdout,
        out.stderr,
    )
}

#[test]
fn version_and_help_cover_s3_surface() {
    let (code, stdout, stderr) = run_in(Path::new("."), &["--version"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let version = String::from_utf8(stdout).unwrap();
    assert_eq!(version.trim(), format!("dsa {}", env!("CARGO_PKG_VERSION")));

    let (code, stdout, stderr) = run_in(Path::new("."), &["--help"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let help = String::from_utf8(stdout).unwrap();
    assert!(help.contains("dsa "), "help version footer missing");
    assert!(help.contains("--out FILE"), "help --out missing");
    assert!(help.contains("receipt line"), "help receipt missing");
    assert!(
        help.contains("Combine with -s for gray size suffixes"),
        "help compact -s text missing"
    );
    assert!(
        !help.contains("Cannot combine with -j, -f, -s or -sp"),
        "help still rejects compact -s"
    );
    assert!(help.contains("With -d, directories show the recursive total"), "help -d --lines text missing");
    assert!(help.contains("-bin, --bin"), "help -bin missing");
    assert!(help.contains("-sum, --sum, --summary"), "help -sum missing");
    assert!(
        help.contains("comma-separated list") && help.contains("-xd \"tasks,*_tests\""),
        "help exclusion comma-list text missing"
    );
    assert!(help.contains("--compact"), "long alias missing");
    assert!(help.contains("--sizes"), "long alias missing");
    assert!(help.contains("dsa map NAME"), "help map missing");
}

#[test]
fn compact_sizes_and_lines_work_together() {
    let work = TempDir::new("compact-s");
    fs::create_dir(work.0.join("sub")).unwrap();
    fs::write(work.0.join("sub/a.txt"), b"aa\n").unwrap();
    fs::write(work.0.join("sub/b.txt"), b"bb\n").unwrap();
    fs::write(work.0.join("big.txt"), vec![b'\n'; 3001]).unwrap();

    let (code, stdout, stderr) = run_in(&work.0, &["-c", "-s"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("sub/ 6 B"), "recursive dir size: {}", text);
    assert!(text.contains("big.txt 2 KB"), "file size: {}", text);
    assert!(!text.contains("L"), "unexpected line suffix without --lines");

    let (code, stdout, stderr) = run_in(&work.0, &["-c", "-s", "--lines"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("sub/ 6 B"), "recursive dir size: {}", text);
    assert!(text.contains("big.txt 2 KB 3001L"), "both suffixes: {}", text);
    assert!(text.contains("a.txt 3 B 1L"), "small suffixes: {}", text);

    let (code, stdout, _) = run_in(&work.0, &["-c", "-d", "-s"]);
    assert_eq!(code, 0);
    assert!(String::from_utf8(stdout).unwrap().contains("sub/ 6 B"));
}

#[test]
fn dir_lines_totals_with_dirs_only() {
    let work = TempDir::new("dir-lines");
    let root = &work.0;
    fs::create_dir_all(root.join("alpha/sub")).unwrap();
    fs::create_dir_all(root.join("beta")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    fs::write(root.join("root.txt"), b"1\n2\n").unwrap();
    fs::write(root.join("alpha/one.txt"), b"1\n").unwrap();
    fs::write(root.join("alpha/sub/two.txt"), b"1\n2\n3\n").unwrap();
    fs::write(root.join("beta/zero.txt"), b"no newline").unwrap();

    let (code, stdout, stderr) = run_in(root, &["-d", "--lines"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("alpha") && text.contains("L4"), "text: {}", text);
    assert!(text.contains("beta") && !text.contains("L0"), "text: {}", text);
    assert!(text.contains("empty"), "text: {}", text);

    let (code, stdout, stderr) = run_in(root, &["-d", "--lines", "-s", "-l", "1"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("alpha/ 8 B L4"), "text: {}", text);
    assert!(text.contains("sub 6 B L3"), "text: {}", text);
    assert!(text.contains("beta/ 10 B") && !text.contains("L0"), "text: {}", text);

    let (code, stdout, stderr) = run_in(root, &["-j", "-d", "--lines"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let json = String::from_utf8(stdout).unwrap();
    assert!(json.contains(r#""Name":"alpha""#));
    assert!(json.contains(r#""IsDirectory":true,"Lines":4"#), "json: {}", json);
    assert!(json.contains(r#""IsDirectory":true,"Lines":0"#), "json: {}", json);

    let (code, stdout, stderr) = run_in(root, &["-c", "-d", "--lines"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("alpha/ 4L"), "compact text: {}", text);
    assert!(text.contains("sub/ 3L"), "compact text: {}", text);
    assert!(text.contains("beta/") && !text.contains("0L"), "compact text: {}", text);

    let (code, stdout, _) = run_in(root, &["-c", "-d", "--lines", "-s"]);
    assert_eq!(code, 0);
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("alpha/ 8 B 4L"), "compact size+lines: {}", text);
    assert!(text.contains("sub/ 6 B 3L"), "compact size+lines: {}", text);

    // Without -d, directories stay as before (no line suffixes).
    let (code, stdout, _) = run_in(root, &["--lines"]);
    assert_eq!(code, 0);
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("root.txt L2"), "normal lines: {}", text);
    assert!(!text.contains("alpha L4"), "normal lines should not show dir lines: {}", text);
}

#[test]
fn bin_flag_shows_cross_platform_binaries_and_folders() {
    let work = TempDir::new("bin");
    let root = &work.0;
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::create_dir_all(root.join("deep/nested")).unwrap();
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::create_dir_all(root.join("scripts/__pycache__")).unwrap();
    fs::create_dir_all(root.join("target/debug/build/pkg/out")).unwrap();
    fs::create_dir_all(root.join("target/debug/deps")).unwrap();
    fs::create_dir_all(root.join("target/release")).unwrap();
    fs::create_dir_all(root.join("build")).unwrap();
    fs::write(root.join("bin/tool"), b"\x7fELF\x02\x01\x01\x00rest").unwrap();
    fs::write(
        root.join("deep/nested/macapp"),
        [0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0],
    )
    .unwrap();
    fs::write(root.join("lib/winlib.dat"), b"MZ\x90\x00").unwrap();
    fs::write(root.join("lib/wasm.mod"), b"\0asm\x01\x00\x00\x00").unwrap();
    fs::write(root.join("scripts/readme.txt"), b"just text\n").unwrap();
    fs::write(root.join("scripts/script"), b"#!/bin/sh\necho hi\n").unwrap();
    fs::write(
        root.join("scripts/__pycache__/readme.cpython-314.pyc"),
        b"\xcb\r\r\nfake pyc",
    )
    .unwrap();
    fs::write(root.join("target/debug/gev.exe"), b"MZ\x90\x00\x01\x02").unwrap();
    fs::write(root.join("target/debug/gev.pdb"), b"pdb").unwrap();
    fs::write(root.join("target/release/tool"), b"\x7fELF\x02\x01\x01\x00abcd").unwrap();
    fs::write(
        root.join("target/debug/build/pkg/out/libx.rlib"),
        b"!<arch>\n",
    )
    .unwrap();
    fs::write(root.join("target/debug/deps/libx.rlib"), b"!<arch>\n").unwrap();
    fs::write(root.join("build/app"), b"\x7fELF\x02\x01\x01\x00").unwrap();

    let (code, stdout, stderr) = run_in(root, &["-bin"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    for expected in [
        "bin/",
        "tool 12 B",
        "deep/",
        "nested/",
        "macapp 8 B",
        "lib/",
        "winlib.dat 4 B",
        "wasm.mod 8 B",
        "target/",
        "debug/",
        "gev.exe 6 B",
        "release/",
        "build/",
        "app 8 B",
    ] {
        assert!(text.contains(expected), "missing {:?} in -bin output:\n{}", expected, text);
    }
    for forbidden in [
        "readme.txt",
        "script",
        ".pyc",
        "__pycache__",
        "pdb",
        "rlib",
        "pkg",
        "deps",
        "libx",
    ] {
        assert!(
            !text.contains(forbidden),
            "unexpected {:?} in -bin output:\n{}",
            forbidden,
            text
        );
    }
    assert!(!text.contains("bin/ 12 B"), "folder sizes should not be shown:\n{}", text);

    let (code, stdout, _) = run_in(root, &["-c", "-bin"]);
    assert_eq!(code, 0);
    let compact = String::from_utf8(stdout).unwrap();
    assert!(compact.contains("bin/tool 12 B"), "compact: {}", compact);
    assert!(compact.contains("deep/nested/macapp 8 B"), "compact: {}", compact);
    assert!(compact.contains("release/tool 12 B"), "compact: {}", compact);
    assert!(compact.contains("build/app 8 B"), "compact: {}", compact);
    for forbidden in ["rlib", ".pyc", "pdb", "deps", "pkg"] {
        assert!(!compact.contains(forbidden), "compact has {:?}: {}", forbidden, compact);
    }

    let (code, stdout, _) = run_in(root, &["-bin", "-l", "1"]);
    assert_eq!(code, 0);
    let limited = String::from_utf8(stdout).unwrap();
    for expected in [
        "tool 12 B",
        "macapp 8 B",
        "gev.exe 6 B",
        "build/",
        "release/",
    ] {
        assert!(
            limited.contains(expected),
            "-bin -l 1 should ignore depth for {:?}: \n{}",
            expected,
            limited
        );
    }

    let (code, stdout, _) = run_in(root, &["-c", "-bin", "-l", "1"]);
    assert_eq!(code, 0);
    let limited_compact = String::from_utf8(stdout).unwrap();
    assert!(
        limited_compact.contains("deep/nested/macapp 8 B"),
        "-c -bin -l 1 hid deep binary: {}",
        limited_compact
    );

    let (code, stdout, _) = run_in(root, &["-j", "-bin", "-l", "1"]);
    assert_eq!(code, 0);
    let limited_json = String::from_utf8(stdout).unwrap();
    assert!(
        limited_json.contains("\"macapp\""),
        "-j -bin -l 1 hid deep binary: {}",
        limited_json
    );

    let (code, stdout, _) = run_in(root, &["-bin", "-is", "*.txt", "-l", "0"]);
    assert_eq!(code, 0);
    let mixed = String::from_utf8(stdout).unwrap();
    assert!(mixed.contains("macapp 8 B"), "-bin -is -l 0 hid binary: {}", mixed);
    assert!(!mixed.contains("readme.txt"), "-is -l 0 ignored depth: {}", mixed);

    let empty_work = TempDir::new("bin-none");
    fs::create_dir_all(empty_work.0.join("src")).unwrap();
    fs::write(empty_work.0.join("src/main.rs"), b"fn main() {}\n").unwrap();
    let (code, stdout, stderr) = run_in(&empty_work.0, &["-bin"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(!text.contains("main.rs"), "source-only repo listed binary: {}", text);
    assert_eq!(text.lines().filter(|l| !l.trim().is_empty()).count(), 1, "should only show root header: {}", text);
}

#[test]
fn bin_flag_bypasses_compact_isolate_and_auto_filter() {
    let work = TempDir::new("bin-combo");
    let root = &work.0;
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("target/release/build/pkg/out")).unwrap();
    fs::create_dir_all(root.join("target/debug")).unwrap();
    fs::create_dir_all(root.join("tests/fixtures")).unwrap();
    fs::create_dir_all(root.join("scripts/__pycache__")).unwrap();
    fs::write(root.join("src/main.rs"), b"fn main() {\n}\n").unwrap();
    fs::write(root.join("target/release/app.exe"), b"MZ\x90\x00\x01\x02").unwrap();
    fs::write(root.join("target/debug/app.exe"), b"MZ\x90\x00\x01\x02").unwrap();
    fs::write(root.join("tests/fixtures/noise.exe"), b"MZ\x90\x00\x01\x02").unwrap();
    fs::write(
        root.join("target/release/build/pkg/out/libx.rlib"),
        b"!<arch>\n",
    )
    .unwrap();
    fs::write(
        root.join("scripts/__pycache__/x.cpython-314.pyc"),
        b"\xcb\r\r\nfake",
    )
    .unwrap();

    let (code, stdout, stderr) = run_in(
        root,
        &["-bin", "-c", "-is", "*.rs", "-af", "--lines"],
    );
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("main.rs"), "filtered source missing:\n{}", text);
    assert!(text.contains("2L"), "source lines missing:\n{}", text);
    assert!(text.contains("app.exe"), "bypassed binary missing:\n{}", text);
    assert!(text.contains("6 B"), "bypassed binary size missing:\n{}", text);
    assert!(!text.contains("0L"), "binary line suffix must not be shown:\n{}", text);
    for forbidden in ["libx", "rlib", ".pyc", "__pycache__", "debug/app.exe", "noise.exe"] {
        assert!(
            !text.contains(forbidden),
            "build cache {:?} leaked into combo:\n{}",
            forbidden,
            text
        );
    }

    let (code, stdout, _) = run_in(root, &["-bin", "-is", "*.rs"]);
    assert_eq!(code, 0);
    let tree = String::from_utf8(stdout).unwrap();
    assert!(tree.contains("app.exe"), "tree binary bypass missing:\n{}", tree);
    assert!(tree.contains("main.rs"), "tree source missing:\n{}", tree);
    assert!(!tree.contains("debug"), "Rust -bin leaked target/debug:\n{}", tree);
    assert!(!tree.contains("noise.exe"), "Rust -bin leaked fixture binary:\n{}", tree);
}

#[test]
fn bin_uses_dominant_language_layout() {
    let work = TempDir::new("bin-project");
    let root = &work.0;
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("target/release")).unwrap();
    fs::create_dir_all(root.join("target/debug")).unwrap();
    fs::create_dir_all(root.join("tests/fixtures")).unwrap();
    fs::write(
        root.join("src/main.rs"),
        b"fn main() {\n    println!(\"hi\");\n}\n",
    )
    .unwrap();
    fs::write(root.join("target/release/app.exe"), b"MZ\x90\x00\x01\x02").unwrap();
    fs::write(root.join("target/debug/app.exe"), b"MZ\x90\x00\x01\x02").unwrap();
    fs::write(root.join("tests/fixtures/noise.exe"), b"MZ\x90\x00\x01\x02").unwrap();

    let (code, stdout, stderr) = run_in(root, &["-bin"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("release/"), "release branch missing:\n{}", text);
    assert!(text.contains("app.exe"), "release binary missing:\n{}", text);
    assert!(!text.contains("debug"), "debug branch leaked:\n{}", text);
    assert!(!text.contains("noise.exe"), "fixture binary leaked:\n{}", text);

    let (code, stdout, _) = run_in(root, &["-c", "-bin"]);
    assert_eq!(code, 0);
    let compact = String::from_utf8(stdout).unwrap();
    assert!(compact.contains("target/release/app.exe"), "compact release missing:\n{}", compact);
    assert!(!compact.contains("debug/app.exe"), "compact debug leaked:\n{}", compact);
    assert!(!compact.contains("noise.exe"), "compact fixture leaked:\n{}", compact);

    // Go dominant over Rust: only Go convention paths are searched.
    let go_work = TempDir::new("bin-go");
    let go_root = &go_work.0;
    fs::create_dir_all(go_root.join("src")).unwrap();
    fs::create_dir_all(go_root.join("bin")).unwrap();
    fs::create_dir_all(go_root.join("target/release")).unwrap();
    fs::write(go_root.join("src/main.rs"), b"fn main() {}\n").unwrap();
    fs::write(
        go_root.join("src/main.go"),
        b"package main\nfunc main() {\n    println(\"hi\")\n    println(\"there\")\n}\n",
    )
    .unwrap();
    fs::write(go_root.join("bin/tool.exe"), b"MZ\x90\x00").unwrap();
    fs::write(go_root.join("target/release/rustapp.exe"), b"MZ\x90\x00").unwrap();
    let (code, stdout, _) = run_in(go_root, &["-bin"]);
    assert_eq!(code, 0);
    let go_text = String::from_utf8(stdout).unwrap();
    assert!(go_text.contains("bin/"), "Go bin branch missing:\n{}", go_text);
    assert!(go_text.contains("tool.exe"), "Go binary missing:\n{}", go_text);
    assert!(!go_text.contains("rustapp.exe"), "Rust path leaked in Go project:\n{}", go_text);
}

#[test]
fn bin_lines_skip_binary_files_in_rows_and_directory_totals() {
    let work = TempDir::new("bin-lines");
    let root = &work.0;
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("other")).unwrap();
    fs::write(root.join("bin/app.exe"), b"MZ\n\n\n").unwrap();
    fs::write(root.join("bin/notes.txt"), b"a\nb\n").unwrap();
    fs::write(root.join("src/main.xyz"), b"1\n2\n3\n4\n").unwrap();
    fs::write(root.join("other/readme.txt"), b"x\n").unwrap();

    // -d --lines directory totals ignore the binary's newlines (2, not 5).
    let (code, stdout, stderr) = run_in(root, &["-bin", "-d", "--lines"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("bin") && text.contains("L2"), "dir total:\n{}", text);
    assert!(!text.contains("L5"), "binary newlines counted in dir total:\n{}", text);
    assert!(text.contains("other") && text.contains("src"), "-d dirs missing:\n{}", text);
    assert!(text.contains("src L4"), "src dir total missing:\n{}", text);
    assert!(!text.contains("main.rs"), "-bin -d expanded an ordinary directory:\n{}", text);
    assert!(text.contains("app.exe"), "-bin did not bypass -d:\n{}", text);
    assert!(text.contains("5 B"), "binary size missing under -d:\n{}", text);
    let app_line = text.lines().find(|l| l.contains("app.exe")).unwrap();
    assert!(!app_line.contains("L3"), "binary line count under -d: {}", app_line);

    let (code, stdout, _) = run_in(root, &["-bin", "-c", "-d", "--lines"]);
    assert_eq!(code, 0);
    let compact = String::from_utf8(stdout).unwrap();
    assert!(compact.contains("bin/ 2L"), "compact dir total:\n{}", compact);
    assert!(!compact.contains("5L"), "compact included binary lines:\n{}", compact);
    assert!(compact.contains("src/") && compact.contains("other/"), "compact -d dirs missing:\n{}", compact);
    assert!(compact.contains("app.exe"), "-bin compact did not bypass -d:\n{}", compact);
    assert!(compact.contains("5 B"), "compact binary size missing under -d:\n{}", compact);

    // Binary rows have size but no line count when -bin is active.
    let (code, stdout, _) = run_in(root, &["-bin", "-is", "*.txt", "--lines"]);
    assert_eq!(code, 0);
    let tree = String::from_utf8(stdout).unwrap();
    let app_line = tree
        .lines()
        .find(|l| l.contains("app.exe"))
        .expect("binary row missing");
    assert!(app_line.contains("5 B"), "binary row size missing: {}", app_line);
    assert!(!app_line.contains("L3"), "binary row counted lines: {}", app_line);
    assert!(!app_line.contains("L\n"), "binary row counted lines: {}", app_line);
    let notes_line = tree
        .lines()
        .find(|l| l.contains("notes.txt"))
        .expect("text row missing");
    assert!(notes_line.contains("L2"), "text row lines missing: {}", notes_line);

    let (code, stdout, _) = run_in(root, &["-j", "-bin", "-is", "*.txt", "--lines"]);
    assert_eq!(code, 0);
    let json = String::from_utf8(stdout).unwrap();
    let app_obj = json
        .split('}')
        .find(|s| s.contains("app.exe"))
        .expect("binary json object missing");
    assert!(!app_obj.contains("\"Lines\""), "binary JSON counted lines: {}", app_obj);
}

#[test]
fn exclude_flags_accept_comma_lists_like_repeated_flags() {
    let work = TempDir::new("exclude-comma");
    let root = &work.0;
    for dir in ["tasks", "foo_tests", "cache-12", "tmp7", "src"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(root.join("tasks/plan.txt"), b"plan\n").unwrap();
    fs::write(root.join("foo_tests/test.txt"), b"test\n").unwrap();
    fs::write(root.join("cache-12/c.txt"), b"cache\n").unwrap();
    fs::write(root.join("tmp7/t.txt"), b"tmp\n").unwrap();
    fs::write(root.join("src/main.txt"), b"src\n").unwrap();
    fs::write(root.join("a.log"), b"log\n").unwrap();
    fs::write(root.join("b.tmp"), b"tmp\n").unwrap();
    fs::write(root.join("c.keep"), b"keep\n").unwrap();

    let run = |args: &[&str]| -> String {
        let (code, stdout, stderr) = run_in(root, args);
        assert_eq!(code, 0, "args {:?} stderr {}", args, String::from_utf8_lossy(&stderr));
        assert!(stderr.is_empty(), "args {:?} stderr {}", args, String::from_utf8_lossy(&stderr));
        String::from_utf8(stdout).unwrap()
    };
    let assert_pair = |comma: &[&str], repeated: &[&str]| -> String {
        let a = run(comma);
        let b = run(repeated);
        assert_eq!(a, b, "comma args {:?} != repeated args {:?}", comma, repeated);
        a
    };

    let dirs = assert_pair(
        &["-l", "2", "-xd", "tasks, *_tests, ,"],
        &["-l", "2", "-xd", "tasks", "-xd", "*_tests"],
    );
    assert!(!dirs.contains("tasks"), "-xd comma leaked tasks:\n{}", dirs);
    assert!(!dirs.contains("foo_tests"), "-xd comma leaked foo_tests:\n{}", dirs);
    assert!(dirs.contains("src"), "-xd removed unrelated dir:\n{}", dirs);

    let files = assert_pair(
        &["-l", "2", "-xf", r"\.log$ , , \.tmp$ "],
        &["-l", "2", "-xf", r"\.log$", "-xf", r"\.tmp$"],
    );
    assert!(!files.contains("a.log"), "-xf comma leaked a.log:\n{}", files);
    assert!(!files.contains("b.tmp"), "-xf comma leaked b.tmp:\n{}", files);
    assert!(files.contains("c.keep"), "-xf removed unrelated file:\n{}", files);

    let dir_regexes = assert_pair(
        &["-l", "2", "-xdr", "^cache-[0-9]+$, , ^tmp[0-9]+$"],
        &["-l", "2", "-xdr", "^cache-[0-9]+$", "-xdr", "^tmp[0-9]+$"],
    );
    assert!(!dir_regexes.contains("cache-12"), "-xdr comma leaked cache-12:\n{}", dir_regexes);
    assert!(!dir_regexes.contains("tmp7"), "-xdr comma leaked tmp7:\n{}", dir_regexes);
    assert!(dir_regexes.contains("src"), "-xdr removed unrelated dir:\n{}", dir_regexes);

    for flag in ["-xd", "-xf", "-xdr"] {
        let (code, _stdout, stderr) = run_in(root, &[flag, " , , "]);
        assert_eq!(code, 2, "{} empty comma list should fail", flag);
        assert!(
            String::from_utf8(stderr).unwrap().contains("expects an exclusion pattern"),
            "{} empty comma list error",
            flag
        );
    }
}

#[test]
fn summary_respects_listing_filters_and_combinations() {
    let work = TempDir::new("sum-filters");
    let root = &work.0;
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
    fs::write(root.join("src/main.rs"), b"// c\nfn main() {\n}\n").unwrap();
    fs::write(root.join("tests/test_main.rs"), b"# t\nfn t() {}\n").unwrap();
    fs::write(root.join("README.md"), b"# Title\n\nDoc\n").unwrap();
    fs::write(root.join("note.txt"), b"note\n").unwrap();
    fs::write(root.join("node_modules/pkg/a.js"), b"const x=1;\n").unwrap();

    let summary = |args: &[&str]| -> String {
        let (code, stdout, stderr) = run_in(root, args);
        assert_eq!(code, 0, "args {:?} stderr {}", args, String::from_utf8_lossy(&stderr));
        assert!(stderr.is_empty(), "args {:?} stderr", args);
        String::from_utf8(stdout).unwrap()
    };

    let all = summary(&["-sum"]);
    assert!(all.contains("production 3 (30.0%)"), "all:\n{}", all);
    assert!(all.contains("tests 2 (20.0%)"), "all tests:\n{}", all);
    assert!(all.contains("docs 4 (40.0%)"), "all docs:\n{}", all);
    assert!(all.contains("comments 1 (10.0%)"), "all comments:\n{}", all);
    assert!(all.contains("total 10\n"), "all total:\n{}", all);
    assert!(!all.contains("Summary:"), "header should be gone:\n{}", all);

    let rs = summary(&["-sum", "-is", "*.rs"]);
    assert!(rs.contains("total 5\n"), "-is filter:\n{}", rs);
    assert!(rs.contains("docs 0 (0.0%)"), "-is docs:\n{}", rs);

    let no_tests = summary(&["-sum", "-xd", "tests"]);
    assert!(no_tests.contains("total 8\n"), "-xd filter:\n{}", no_tests);
    assert!(no_tests.contains("tests 0 (0.0%)"), "-xd tests:\n{}", no_tests);

    let no_txt = summary(&["-sum", "-xf", r"\.txt$"]);
    assert!(no_txt.contains("total 9\n"), "-xf filter:\n{}", no_txt);

    let matched = summary(&["-sum", "-mf", "main", "0", "2"]);
    assert!(matched.contains("total 3\n"), "-mf filter:\n{}", matched);
    assert!(matched.contains("docs 0 (0.0%)"), "-mf docs:\n{}", matched);

    // -af works with or without -c with -sum, excludes node_modules,
    // and keeps .md/.txt docs in the docs total.
    for args in [
        vec!["-sum", "-af"],
        vec!["-sum", "-c", "-af"],
    ] {
        let out = summary(&args);
        assert!(out.contains("docs 4 (44.4%)"), "args {:?}:\n{}", args, out);
        assert!(out.contains("total 9\n"), "args {:?}:\n{}", args, out);
    }

    // -d listing is shown before the summary.
    let dirs = summary(&["-d", "-sum"]);
    assert!(dirs.contains("src"), "-d listing missing dirs:\n{}", dirs);
    assert!(dirs.contains("tests"), "-d listing missing dirs:\n{}", dirs);
    assert!(!dirs.contains("Summary:"), "summary header should be gone:\n{}", dirs);
    assert!(dirs.contains("total 10\n"), "summary total missing:\n{}", dirs);

    // -j -sum outputs valid JSON with Summary and Entries.
    let json = summary(&["-j", "-sum", "-l", "2", "-is", "*.rs"]);
    assert!(json.starts_with("{\"Summary\":{" ), "json shape:\n{}", json);
    assert!(json.contains("\"Production\":2"), "json production:\n{}", json);
    assert!(json.contains("\"Total\":5"), "json total:\n{}", json);
    assert!(json.contains("\"Entries\":["), "json entries:\n{}", json);
    assert!(json.contains("main.rs"), "json entries content:\n{}", json);
}

#[test]
fn summary_auto_filter_counts_only_md_txt_docs() {
    let work = TempDir::new("sum-af-docs");
    let root = &work.0;
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join("fixtures")).unwrap();
    fs::write(root.join("src/main.rs"), b"fn main() {\n    let x = 1;\n}\n").unwrap();
    fs::write(root.join("README.md"), b"# Title\n\nDoc\n").unwrap();
    fs::write(root.join("notes.txt"), b"one\ntwo\n").unwrap();
    fs::write(root.join("manual.markdown"), b"# Manual\n\nBody\n").unwrap();
    fs::write(root.join("docs/guide.adoc"), b"= Guide\n\nbody\n").unwrap();
    fs::write(root.join("fixtures/ignored.md"), b"ignored\n").unwrap();

    let run = |args: &[&str]| -> String {
        let (code, stdout, stderr) = run_in(root, args);
        assert_eq!(code, 0, "args {:?} stderr {}", args, String::from_utf8_lossy(&stderr));
        assert!(stderr.is_empty(), "args {:?} stderr {}", args, String::from_utf8_lossy(&stderr));
        String::from_utf8(stdout).unwrap()
    };

    let filtered = run(&["-sum", "-af"]);
    assert!(
        filtered.contains("production 3 (37.5%)  tests 0 (0.0%)  docs 5 (62.5%)  comments 0 (0.0%)"),
        "-af docs should be README.md + notes.txt only:\n{}",
        filtered
    );
    assert!(filtered.contains("total 8\n"), "-af total:\n{}", filtered);

    let all = run(&["-sum"]);
    assert!(all.contains("total 15\n"), "unfiltered total:\n{}", all);
    assert!(all.contains("docs 12 (80.0%)"), "unfiltered docs:\n{}", all);

    let excluded_tasks = run(&["-sum", "-af", "-xd", "docs"]);
    assert!(
        excluded_tasks.contains("docs 5 (62.5%)"),
        "-xd should exclude docs directory even with -af:\n{}",
        excluded_tasks
    );

    let excluded_md = run(&["-sum", "-af", "-xf", r"\.txt$"]);
    assert!(
        excluded_md.contains("docs 3 (50.0%)"),
        "-xf should still filter txt docs with -af:\n{}",
        excluded_md
    );
}

#[test]
fn summary_counts_inline_and_path_tests_accurately() {
    let work = TempDir::new("sum-test-accuracy");
    let root = &work.0;
    fs::create_dir_all(root.join("src/app/ipc_integration_tests")).unwrap();
    fs::create_dir_all(root.join("src/context")).unwrap();
    fs::write(
        root.join("src/main.rs"),
        b"fn main() {\n    let x = 1; // trailing code comment\n}\n\n// production comment\n#[cfg(test)]\nmod tests {\n    // test comment\n    #[test]\n    fn works() {\n        let value = \"// not comment\";\n        assert_eq!(value.len(), 14);\n    }\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("src/features_tests.rs"),
        b"fn helper() {\n    let _ = 1;\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("src/context/tests.rs"),
        b"fn t() {\n    assert!(true);\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("src/app/ipc_integration_tests/attach.rs"),
        b"fn attach() {\n    let _ = 1;\n}\n",
    )
    .unwrap();
    fs::write(root.join("src/test_support.rs"), b"pub fn helper() {}\n").unwrap();
    fs::write(root.join("src/contest.rs"), b"pub fn contest() {}\n").unwrap();
    fs::write(root.join("src/latest.rs"), b"pub fn latest() {}\n").unwrap();
    fs::write(root.join("README.md"), b"# Title\n\nDocs\n").unwrap();

    let (code, stdout, stderr) = run_in(root, &["-sum"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty(), "stderr: {}", String::from_utf8_lossy(&stderr));
    let text = String::from_utf8(stdout).unwrap();
    assert!(
        text.contains(
            "production 6 (20.7%)  tests 18 (62.1%)  docs 3 (10.3%)  comments 2 (6.9%)"
        ),
        "summary mismatch:\n{}",
        text
    );
    assert!(text.contains("total 29\n"), "total mismatch:\n{}", text);
}

#[test]
fn summary_flag_reports_categories_and_percentages() {
    let work = TempDir::new("sum");
    let root = &work.0;
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::write(
        root.join("src/main.rs"),
        b"// comment\nfn main() {\n    println!(\"hi\");\n}\n\n",
    )
    .unwrap();
    fs::write(
        root.join("tests/test_main.rs"),
        b"// test comment\n#[test]\nfn t() {\n    assert!(true);\n}\n\n",
    )
    .unwrap();
    fs::write(root.join("README.md"), b"# Title\n\nSome docs\n").unwrap();
    fs::write(root.join("notes.txt"), b"hello\n").unwrap();

    let (code, stdout, stderr) = run_in(root, &["-sum"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout.clone()).unwrap();
    assert!(!text.contains("Summary:"), "summary header should be gone:\n{}", text);
    assert!(text.contains("production 4 (26.7%)"), "production count:\n{}", text);
    assert!(text.contains("tests 5 (33.3%)"), "tests count:\n{}", text);
    assert!(text.contains("docs 4 (26.7%)"), "docs count:\n{}", text);
    assert!(text.contains("comments 2 (13.3%)"), "comments count:\n{}", text);
    assert!(text.contains("total 15\n"), "total count:\n{}", text);
    assert!(text.contains("\n\nproduction 4"), "expected one blank line before summary:\n{}", text);
    assert!(!text.contains("\n\n\nproduction 4"), "expected only one blank line before summary:\n{}", text);
    let (code2, stdout2, _) = run_in(root, &["--summary"]);
    assert_eq!(code2, 0);
    assert_eq!(stdout, stdout2);

    // -sum with --out writes the summary and a receipt.
    let out_file = root.join("summary.txt");
    let (code3, receipt, stderr3) = run_in(
        root,
        &["--out", out_file.to_str().unwrap(), "-sum"],
    );
    assert_eq!(code3, 0);
    assert!(stderr3.is_empty());
    assert_eq!(fs::read_to_string(&out_file).unwrap(), text);
    assert!(String::from_utf8(receipt).unwrap().contains("4 entries"));
}

#[test]
fn agent_out_writes_plain_view_and_receipt() {
    let work = TempDir::new("out");
    let target = work.0.join("project");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("a.txt"), b"a\n").unwrap();
    fs::write(target.join("b.txt"), b"bb\n").unwrap();

    let out_file = work.0.join("view.txt");
    let (code, stdout, stderr) = run_in(
        &work.0,
        &[
            "--out",
            out_file.to_str().unwrap(),
            "project",
        ],
    );
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let receipt = String::from_utf8(stdout).unwrap();
    let bytes = fs::read(&out_file).unwrap();
    let expected_receipt = format!(
        "dsa: wrote {} (2 entries, {} bytes)\n",
        out_file.to_str().unwrap(),
        bytes.len()
    );
    assert_eq!(receipt, expected_receipt);
    let (_, direct, _) = run_in(&work.0, &["project"]);
    assert_eq!(bytes, direct, "agent view differs from normal plain view");
    assert!(!bytes.windows(2).any(|w| w == b"\x1b["));

    // JSON agent mode and empty listing both write a receipt/file.
    let json_file = work.0.join("view.json");
    let (code, stdout, _) = run_in(
        &work.0,
        &["--out", json_file.to_str().unwrap(), "--json", "project"],
    );
    assert_eq!(code, 0);
    let bytes = fs::read(&json_file).unwrap();
    assert!(bytes.starts_with(b"["));
    assert!(String::from_utf8(stdout)
        .unwrap()
        .starts_with(&format!("dsa: wrote {} (2 entries,", json_file.to_str().unwrap())));

    let empty = work.0.join("empty");
    fs::create_dir(&empty).unwrap();
    let empty_file = work.0.join("empty.txt");
    let (code, stdout, _) = run_in(
        &work.0,
        &["--out", empty_file.to_str().unwrap(), "empty"],
    );
    assert_eq!(code, 0);
    let bytes = fs::read(&empty_file).unwrap();
    assert_eq!(
        String::from_utf8(stdout).unwrap(),
        format!(
            "dsa: wrote {} (0 entries, {} bytes)\n",
            empty_file.to_str().unwrap(),
            bytes.len()
        )
    );

    // Listing failure exits 1 and does not write a receipt/file.
    let missing_file = work.0.join("missing.txt");
    let (code, stdout, stderr) = run_in(
        &work.0,
        &["--out", missing_file.to_str().unwrap(), "no-such-dir"],
    );
    assert_eq!(code, 1);
    assert!(stdout.is_empty());
    assert!(String::from_utf8(stderr).unwrap().contains("cannot list directory"));
    assert!(!missing_file.exists());

    // Write failure exits 1 with a clear stderr message and no receipt.
    let bad_file = work.0.join("no-such-dir/view.txt");
    let (code, stdout, stderr) = run_in(
        &work.0,
        &["--out", bad_file.to_str().unwrap(), "project"],
    );
    assert_eq!(code, 1);
    assert!(stdout.is_empty());
    assert!(String::from_utf8(stderr).unwrap().contains("cannot write"));

    let (code, stdout, stderr) = run_in(&work.0, &["--out"]);
    assert_eq!(code, 2);
    assert!(stdout.is_empty());
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "dsa: --out expects a file path\n"
    );
}

#[test]
fn update_reports_up_to_date_against_mock_release() {
    let work = TempDir::new("update");
    let meta = work.0.join("release.json");
    fs::write(
        &meta,
        format!(
            r#"{{"tag_name":"v{}","assets":[]}}"#,
            env!("CARGO_PKG_VERSION")
        ),
    )
    .unwrap();
    let url = format!(
        "file://{}",
        meta.to_string_lossy().replace('\\', "/")
    );
    let output = Command::new(env!("CARGO_BIN_EXE_dsa"))
        .arg("--update")
        .env("DSA_UPDATE_API_URL", url)
        .output()
        .expect("run --update");
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("dsa: already up to date ({})\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn index_vars_file_protocol_works_for_both_shells() {
    let work = TempDir::new("indexvars");
    let files = work.0.join("dir");
    fs::create_dir(&files).unwrap();
    fs::write(files.join("b.txt"), b"b\n").unwrap();
    fs::write(files.join("a.txt"), b"a\n").unwrap();

    let (direct_code, direct_out, direct_err) = run_in(&work.0, &["-i", "dir"]);
    assert_eq!(direct_code, 0);
    assert!(direct_err.is_empty());

    let bash_file = work.0.join("vars.sh");
    let (code, stdout, stderr) = run_in(
        &work.0,
        &[
            "-i",
            "--index-vars-file",
            bash_file.to_str().unwrap(),
            "--shell=bash",
            "dir",
        ],
    );
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    assert_eq!(stdout, direct_out, "protocol option changed stdout");
    let bash_text = fs::read_to_string(&bash_file).unwrap();
    assert!(bash_text.starts_with("_asd_index_var_count=2\n"));
    assert!(bash_text.contains("a1='"));
    assert!(bash_text.contains("/dir/a.txt'"));
    assert!(bash_text.contains("a2='"));
    assert!(bash_text.contains("/dir/b.txt'"));

    let ps_file = work.0.join("vars.ps1");
    let (code, stdout, stderr) = run_in(
        &work.0,
        &[
            "-i",
            "--index-vars-file",
            ps_file.to_str().unwrap(),
            "--shell=powershell",
            "-j",
            "dir",
        ],
    );
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    assert!(stdout.starts_with(b"["));
    let ps_text = fs::read_to_string(&ps_file).unwrap();
    assert!(ps_text.starts_with("$global:_asd_index_var_count = 2\n"));
    assert!(ps_text.contains("$global:a1 = '"));
    assert!(ps_text.contains("$global:a2 = '"));

    // Empty listing still writes the count=0 file.
    let empty = work.0.join("empty");
    fs::create_dir(&empty).unwrap();
    let empty_bash = work.0.join("empty.sh");
    let (code, _, stderr) = run_in(
        &work.0,
        &[
            "-i",
            &format!("--index-vars-file={}", empty_bash.to_str().unwrap()),
            "--shell",
            "bash",
            "empty",
        ],
    );
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    assert_eq!(
        fs::read_to_string(&empty_bash).unwrap(),
        "_asd_index_var_count=0\n"
    );
    let empty_ps = work.0.join("empty.ps1");
    let (code, _, _) = run_in(
        &work.0,
        &[
            "-i",
            &format!("--index-vars-file={}", empty_ps.to_str().unwrap()),
            "--shell=powershell",
            "empty",
        ],
    );
    assert_eq!(code, 0);
    assert_eq!(
        fs::read_to_string(&empty_ps).unwrap(),
        "$global:_asd_index_var_count = 0\n"
    );

    // Invalid shell is a usage error.
    let (code, stdout, stderr) = run_in(
        &work.0,
        &["-i", "--index-vars-file=x", "--shell=fish", "dir"],
    );
    assert_eq!(code, 2);
    assert!(stdout.is_empty());
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "dsa: --shell expects bash or powershell\n"
    );
}

#[test]
fn map_zero_matches_preset_flags_and_hides_auto_filter_note() {
    let work = TempDir::new("map-zero");
    let root = &work.0;
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("archive/old")).unwrap();
    fs::create_dir_all(root.join("fixtures")).unwrap();
    fs::write(root.join("src/main.rs"), b"fn main() {}\n").unwrap();
    fs::write(root.join("archive/old/notes.txt"), b"old\n").unwrap();
    fs::write(root.join("fixtures/case.rs"), b"fn test() {}\n").unwrap();
    fs::write(root.join("app.exe"), b"MZ\x00\x00").unwrap();

    let (map_code, map_out, map_err) = run_in(root, &["map", "0"]);
    let (direct_code, direct_out, direct_err) = run_in(
        root,
        &["-bin", "--lines", "-d", "-c", "-af", "-sum", "-xd", "archive"],
    );
    assert_eq!(map_code, direct_code, "exit code mismatch");
    assert_eq!(map_err, direct_err, "stderr mismatch");
    assert_eq!(map_out, direct_out, "map 0 output differs from preset flags");
    assert_eq!(map_code, 0);
    assert!(
        !String::from_utf8_lossy(&map_out).contains("auto filter:"),
        "auto filter note should not be shown:\n{}",
        String::from_utf8_lossy(&map_out)
    );

    let (code, stdout, stderr) = run_in(root, &["map", "99"]);
    assert_eq!(code, 2);
    assert!(stdout.is_empty());
    let stderr = String::from_utf8(stderr).unwrap();
    assert!(
        stderr.starts_with("dsa: unknown map 99 (available: "),
        "unexpected stderr: {}",
        stderr
    );
}

#[test]
fn map_presets_come_from_project_root_config() {
    let work = TempDir::new("map-config");
    let root = &work.0;
    fs::write(
        root.join(".dsa-map"),
        "# presets\n\
         map 0: -c -af -xd \"archive,fixtures\"\n\
         map 1: -c --lines -xd \"archive,fixtures\"\n",
    )
    .unwrap();
    fs::create_dir(root.join("archive")).unwrap();
    fs::create_dir(root.join("fixtures")).unwrap();
    fs::write(root.join("archive/old.txt"), b"old\n").unwrap();
    fs::write(root.join("fixtures/case.rs"), b"fn test() {}\n").unwrap();
    fs::write(root.join("main.rs"), b"fn main() {}\n").unwrap();

    let (code, stdout, stderr) = run_in(root, &["map", "0"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("main.rs"), "map 0 config output: {}", text);
    assert!(!text.contains("old.txt"), "map 0 should exclude archive: {}", text);
    assert!(!text.contains("case.rs"), "map 0 should exclude fixtures: {}", text);

    let (code, stdout, stderr) = run_in(root, &["map", "1"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("main.rs"), "map 1 config output: {}", text);
    assert!(text.contains("1L"), "map 1 should include --lines: {}", text);
}

#[test]
fn source_flag_auto_isolates_dominant_source_extension() {
    let work = TempDir::new("source-flag");
    let root = &work.0;
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/main.rs"), b"fn main() {}\n").unwrap();
    fs::write(
        root.join("src/app.go"),
        b"package main\nfunc main() {}\nfunc a() {}\nfunc b() {}\n",
    )
    .unwrap();
    fs::write(root.join("README.md"), b"# title\n".repeat(100)).unwrap();
    fs::write(root.join("notes.txt"), b"note\n".repeat(100)).unwrap();

    let (code, stdout, stderr) = run_in(root, &["-c", "--source"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("app.go"), "dominant source missing:\n{}", text);
    assert!(!text.contains("main.rs"), "minor source should be hidden:\n{}", text);
    assert!(!text.contains("README.md"), "md should be hidden:\n{}", text);
    assert!(!text.contains("notes.txt"), "txt should be hidden:\n{}", text);

    let (code, stdout, stderr) = run_in(root, &["-c", "-is", "*.rs", "--source"]);
    assert_eq!(code, 0);
    assert!(stderr.is_empty());
    let text = String::from_utf8(stdout).unwrap();
    assert!(text.contains("app.go") || text.contains("main.rs"), "source should still isolate:\n{}", text);
}

#[test]
fn github_shorthand_reuses_cached_clone_like_local_path() {
    let work = TempDir::new("remote-cache");
    let repo = work.0.join("temp/black-ether/repoo");
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::write(repo.join("src/main.rs"), b"fn main() {\n}\n").unwrap();
    fs::write(repo.join("README.md"), b"# repoo\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_dsa"))
        .args(["-c", "-s", "black-ether/repoo"])
        .current_dir(&work.0)
        .env("DSA_REPO", &work.0)
        .env("NO_COLOR", "1")
        .env("COLUMNS", "100")
        .env("LC_ALL", "C.UTF-8")
        .env("TERM", "dumb")
        .output()
        .expect("run dsa");
    assert_eq!(out.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(out.stderr.is_empty());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("repoo/"), "root name: {}", text);
    assert!(text.contains("main.rs"), "repo file listed: {}", text);
    assert!(text.contains("README.md"), "repo file listed: {}", text);
    assert!(!work.0.join("temp").join("ignored").exists());
}

#[test]
fn github_shorthand_errors_when_clone_cannot_be_created() {
    let work = TempDir::new("remote-error");
    let blocker = work.0.join("temp/black-ether");
    fs::create_dir_all(&blocker).unwrap();
    fs::write(blocker.join("repoo"), b"not a directory").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dsa"))
        .args(["black-ether/repoo"])
        .current_dir(&work.0)
        .env("DSA_REPO", &work.0)
        .env("NO_COLOR", "1")
        .output()
        .expect("run dsa");
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.starts_with("dsa: could not clone github.com/black-ether/repoo"), "stderr: {}", err);
}
