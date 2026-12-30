use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn bash_path(path: &Path) -> String {
    let raw = path.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        let s = raw.replace('\\', "/");
        let bytes = s.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            let drive = (bytes[0] as char).to_ascii_lowercase();
            let rest = s[2..].trim_start_matches('/');
            return format!("/{}/{}", drive, rest);
        }
        s
    }
    #[cfg(not(windows))]
    {
        raw
    }
}

fn find_bash() -> PathBuf {
    if let Ok(explicit) = std::env::var("DSA_TEST_BASH") {
        if !explicit.is_empty() {
            return PathBuf::from(explicit);
        }
    }
    #[cfg(windows)]
    {
        let candidates = [
            r"C:\Program Files\Git\usr\bin\bash.exe",
            r"C:\Program Files\Git\bin\bash.exe",
            r"C:\Program Files (x86)\Git\usr\bin\bash.exe",
        ];
        for candidate in candidates {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return path;
            }
        }
    }
    PathBuf::from("bash")
}

struct Work {
    root: PathBuf,
    fixtures: PathBuf,
}

impl Work {
    fn new() -> Self {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let base = std::env::temp_dir().join(format!(
            "dsa-golden-{}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("create work dir");
        let fixtures = base.join("fixtures");
        let builder = manifest_dir.join("tests/golden/fixture_builder.sh");
        let status = Command::new(find_bash())
            .arg(bash_path(&builder))
            .arg(bash_path(&fixtures))
            .status()
            .expect("run fixture builder");
        assert!(status.success(), "fixture builder failed");
        Self { root: base, fixtures }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn posix_display(path: &Path) -> String {
    let raw = path.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            return format!("//{}", rest.replace('\\', "/"));
        }
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            return rest.replace('\\', "/");
        }
        return raw.replace('\\', "/");
    }
    #[cfg(not(windows))]
    {
        raw
    }
}

fn normalize(bytes: &[u8], root: &str) -> Vec<u8> {
    let needle = root.as_bytes();
    let replacement = b"{ROOT}";
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + needle.len() <= bytes.len() && &bytes[i..i + needle.len()] == needle {
            out.extend_from_slice(replacement);
            i += needle.len();
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

fn run_dsa(fixture_dir: &Path, args: &[String]) -> (i32, Vec<u8>, Vec<u8>) {
    let output = Command::new(env!("CARGO_BIN_EXE_dsa"))
        .args(args)
        .current_dir(fixture_dir)
        .env("NO_COLOR", "1")
        .env("COLUMNS", "100")
        .env("LC_ALL", "C.UTF-8")
        .env("TERM", "dumb")
        .output()
        .expect("run dsa");
    (
        output.status.code().unwrap_or(-1),
        output.stdout,
        output.stderr,
    )
}

fn assert_same(case: &str, what: &str, actual: &[u8], expected: &[u8]) {
    if actual != expected {
        panic!(
            "case {}: {} mismatch\n--- expected ---\n{}\n--- actual ---\n{}",
            case,
            what,
            String::from_utf8_lossy(expected),
            String::from_utf8_lossy(actual)
        );
    }
}

#[test]
fn golden_suite_byte_for_byte() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cases_path = manifest_dir.join("tests/golden/cases.tsv");
    let expected_dir = manifest_dir.join("tests/golden/expected");
    let text = fs::read_to_string(&cases_path).expect("read cases.tsv");
    let work = Work::new();
    let mut ran = 0;

    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        assert!(fields.len() >= 3, "bad case line: {}", line);
        let id = fields[0];
        let scope = fields[1];
        if scope != "s1" && scope != "s2" {
            continue;
        }
        let fixture = fields[2];
        let args: Vec<String> = fields[3..].iter().map(|s| (*s).to_string()).collect();
        let fixture_dir = work.fixtures.join(fixture);
        assert!(fixture_dir.is_dir(), "missing fixture {} for {}", fixture, id);
        let canonical = fs::canonicalize(&fixture_dir).expect("canonical fixture");
        let root = posix_display(&canonical);

        let (code, stdout, stderr) = run_dsa(&fixture_dir, &args);
        let stdout = normalize(&stdout, &root);
        let stderr = normalize(&stderr, &root);

        let exp_stdout = fs::read(expected_dir.join(format!("{}.stdout", id))).expect("expected stdout");
        let exp_stderr = fs::read(expected_dir.join(format!("{}.stderr", id))).expect("expected stderr");
        let exp_exit = fs::read_to_string(expected_dir.join(format!("{}.exit", id))).expect("expected exit");
        let expected_code: i32 = exp_exit.trim().parse().expect("exit code");
        assert_eq!(code, expected_code, "case {}: exit code mismatch", id);
        assert_same(id, "stdout", &stdout, &exp_stdout);
        assert_same(id, "stderr", &stderr, &exp_stderr);
        ran += 1;
    }
    assert!(ran > 0, "no golden cases ran");
}

#[test]
fn long_flag_aliases_match_short_twins() {
    let work = Work::new();
    let fixture_dir = work.fixtures.join("basic");
    let pairs: Vec<(Vec<&str>, Vec<&str>)> = vec![
        (vec!["-a", "-l", "1"], vec!["--all", "--depth", "1"]),
        (vec!["-d", "-l", "1"], vec!["--dirs-only", "-l", "1"]),
        (vec!["-l", "1"], vec!["--depth", "1"]),
        (vec!["-i"], vec!["--index"]),
        (vec!["-j", "-l", "1"], vec!["--json", "-l", "1"]),
        (vec!["-f", "-l", "1"], vec!["--folder-counts", "-l", "1"]),
        (vec!["-s", "-l", "1"], vec!["--sizes", "-l", "1"]),
        (vec!["-sp", "df,nd"], vec!["--sort", "df,nd"]),
        (vec!["-xf", r"\.log$"], vec!["--exclude-file", r"\.log$"]),
        (vec!["-xd", "CACHE-*"], vec!["--exclude-dir", "CACHE-*"]),
        (
            vec!["-xdr", "^cache-[0-9]+$"],
            vec!["--exclude-dir-regex", "^cache-[0-9]+$"],
        ),
        (vec!["--lines"], vec!["--lines"]),
        (vec!["-c"], vec!["--compact"]),
        (vec!["-af"], vec!["--auto-filter"]),
        (vec!["-is", "*.md"], vec!["--isolate", "*.md"]),
        (vec!["-mf", "alpha.txt", "0", "1"], vec!["--match-file", "alpha.txt", "0", "1"]),
        (vec!["-mfd", "nested"], vec!["--match-folder", "nested"]),
        (vec!["-h"], vec!["--help"]),
        (vec!["-l", "x"], vec!["--depth", "x"]),
        (vec!["-sp", "bogus"], vec!["--sort", "bogus"]),
        (vec!["-xf", "["], vec!["--exclude-file", "["]),
        (vec!["-xd"], vec!["--exclude-dir"]),
        (vec!["-xdr", "("], vec!["--exclude-dir-regex", "("]),
        (vec!["-is"], vec!["--isolate"]),
        (vec!["-is", ","], vec!["--isolate", ","]),
        (vec!["-mf"], vec!["--match-file"]),
        (vec!["-mf", "a/b"], vec!["--match-file", "a/b"]),
        (vec!["-mfd"], vec!["--match-folder"]),
        (vec!["-mfd", "a/b"], vec!["--match-folder", "a/b"]),
        (
            vec!["-c", "-af"],
            vec!["--compact", "--auto-filter"],
        ),
        (
            vec!["-c", "-is", "*.md"],
            vec!["--compact", "--isolate", "*.md"],
        ),
        (
            vec!["-c", "-mf", "alpha.txt", "0", "1"],
            vec!["--compact", "--match-file", "alpha.txt", "0", "1"],
        ),
        (
            vec!["-c", "-mfd", "nested"],
            vec!["--compact", "--match-folder", "nested"],
        ),
        (vec!["-c", "-l", "1"], vec!["--compact", "--depth", "1"]),
        (vec!["-c", "-i"], vec!["--compact", "--index"]),
        (vec!["-c", "--lines"], vec!["--compact", "--lines"]),
        (
            vec!["-l", "2", "-is", "md"],
            vec!["-l", "2", "--isolate", "md"],
        ),
    ];
    for (short_args, long_args) in pairs {
        let short: Vec<String> = short_args.iter().map(|s| (*s).to_string()).collect();
        let long: Vec<String> = long_args.iter().map(|s| (*s).to_string()).collect();
        let (sc, so, se) = run_dsa(&fixture_dir, &short);
        let (lc, lo, le) = run_dsa(&fixture_dir, &long);
        assert_eq!(sc, lc, "exit differs: {:?} vs {:?}", short_args, long_args);
        assert_eq!(so, lo, "stdout differs: {:?} vs {:?}", short_args, long_args);
        assert_eq!(se, le, "stderr differs: {:?} vs {:?}", short_args, long_args);
    }
}

#[test]
fn compact_flag_errors_and_agent_stub() {
    let work = Work::new();
    let fixture_dir = work.fixtures.join("basic");
    let error_cases: Vec<(Vec<&str>, &str)> = vec![
        (vec!["-c", "-j"], "dsa: -c cannot combine with -j\n"),
        (
            vec!["-c", "-f"],
            "dsa: -c is a clean tree, directories first; use --lines for line counts\n",
        ),
        (
            vec!["-c", "-s"],
            "dsa: -c is a clean tree, directories first; use --lines for line counts\n",
        ),
        (
            vec!["-c", "-sp", "n"],
            "dsa: -c is a clean tree, directories first; use --lines for line counts\n",
        ),
        (vec!["-af"], "dsa: -af only applies with -c\n"),
        (vec!["-is"], "dsa: -is expects a pattern, e.g. -is '*.md'\n"),
        (
            vec!["-is", ","],
            "dsa: -is expects a pattern, e.g. -is '*.md,*.py'\n",
        ),
        (
            vec!["-mf"],
            "dsa: -mf expects an exact name, e.g. dsa -mf README.md 30 2\n",
        ),
        (
            vec!["-mf", "a/b"],
            "dsa: -mf expects an exact name, e.g. dsa -mf README.md 30 2\n",
        ),
        (
            vec!["-mfd"],
            "dsa: -mfd expects an exact name, e.g. dsa -mfd README.md 30 2\n",
        ),
        (
            vec!["-mfd", "a/b"],
            "dsa: -mfd expects an exact name, e.g. dsa -mfd README.md 30 2\n",
        ),
    ];
    for (args, expected) in error_cases {
        let args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        let (code, stdout, stderr) = run_dsa(&fixture_dir, &args);
        assert_eq!(code, 2, "error case {:?} exit", args);
        assert!(stdout.is_empty(), "error case {:?} wrote stdout", args);
        assert_eq!(
            String::from_utf8_lossy(&stderr),
            expected,
            "error case {:?} stderr",
            args
        );
    }
    let (code, stdout, stderr) = run_dsa(&fixture_dir, &["--out".into(), "view.txt".into()]);
    assert_eq!(code, 2);
    assert!(stdout.is_empty());
    assert!(String::from_utf8_lossy(&stderr).contains("not implemented yet"));
}

#[test]
fn redirected_output_is_plain_even_with_color_config() {
    let work = Work::new();
    let fixture_dir = work.fixtures.join("basic");
    let config_root = work.root.join("config");
    let config = config_root.join("powerpath-bash/colors.conf");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, b"file=red\nfolder=bold blue\n").unwrap();
    for args in [vec!["-l", "1"], vec!["-c"], vec!["-c", "-af"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_dsa"))
            .args(&args)
            .current_dir(&fixture_dir)
            .env("COLUMNS", "100")
            .env("LC_ALL", "C.UTF-8")
            .env("TERM", "xterm")
            .env_remove("NO_COLOR")
            .env("XDG_CONFIG_HOME", &config_root)
            .output()
            .expect("run dsa");
        assert!(output.status.success(), "args {:?}", args);
        assert!(
            !output.stdout.windows(2).any(|w| w == b"\x1b["),
            "redirected output for {:?} unexpectedly contained ANSI colors",
            args
        );
    }
}

#[test]
fn isolate_spellings_are_equivalent() {
    let work = Work::new();
    let fixture_dir = work.fixtures.join("basic");
    for prefix in [
        vec!["-l", "2"],
        vec!["-c"],
    ] {
        let mut outputs = Vec::new();
        for pattern in ["md", ".md", "*.md", "MD"] {
            let mut args: Vec<String> =
                prefix.iter().map(|s| (*s).to_string()).collect();
            args.push("-is".to_string());
            args.push(pattern.to_string());
            let (code, stdout, stderr) = run_dsa(&fixture_dir, &args);
            assert_eq!(code, 0, "pattern {} args {:?}", pattern, args);
            assert!(stderr.is_empty());
            outputs.push((pattern, stdout));
        }
        let first = outputs[0].1.clone();
        for (pattern, out) in outputs {
            assert_eq!(out, first, "pattern {} differs", pattern);
        }
    }
}

#[test]
fn unquoted_isolate_shell_glob_is_consumed() {
    let work = Work::new();
    let dir = work.root.join("unquote");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.md"), b"a\n").unwrap();
    fs::write(dir.join("b.md"), b"b\n").unwrap();
    fs::write(dir.join("c.txt"), b"c\n").unwrap();
    let globbed = run_dsa(&dir, &["-is".into(), "*.md".into()]);
    let expanded = run_dsa(
        &dir,
        &["-is".into(), "a.md".into(), "b.md".into()],
    );
    assert_eq!(globbed.0, 0);
    assert_eq!(expanded.0, 0);
    assert_eq!(globbed.1, expanded.1);
    assert_eq!(globbed.2, expanded.2);
    let text = String::from_utf8_lossy(&globbed.1);
    assert!(text.contains("a.md"));
    assert!(text.contains("b.md"));
    assert!(!text.contains("c.txt"));
}
