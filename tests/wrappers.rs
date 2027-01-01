use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Work {
    root: PathBuf,
}

impl Work {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "dsa-wrappers-{}-{}-{}-{}",
            tag,
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn wrapper_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("wrappers").join(name)
}

fn binary_name() -> &'static str {
    if cfg!(windows) {
        "dsa.exe"
    } else {
        "dsa"
    }
}

fn copy_binary(dest_dir: &Path) {
    fs::create_dir_all(dest_dir).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_dsa"), dest_dir.join(binary_name())).unwrap();
}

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

fn find_bash() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("DSA_TEST_BASH") {
        if !explicit.is_empty() {
            return Some(PathBuf::from(explicit));
        }
    }
    #[cfg(windows)]
    {
        for candidate in [
            r"C:\Program Files\Git\bin\bash.exe",
            r"C:\Program Files\Git\usr\bin\bash.exe",
            r"C:\Program Files (x86)\Git\bin\bash.exe",
        ] {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    let path = PathBuf::from("bash");
    Command::new(&path)
        .arg("-c")
        .arg("exit 0")
        .status()
        .ok()
        .filter(|s| s.success())
        .map(|_| path)
}

fn find_powershells() -> Vec<PathBuf> {
    if let Ok(explicit) = std::env::var("DSA_TEST_POWERSHELL") {
        if !explicit.is_empty() {
            return vec![PathBuf::from(explicit)];
        }
    }
    let names: &[&str] = if cfg!(windows) {
        &["powershell.exe", "pwsh.exe"]
    } else {
        &["pwsh"]
    };
    let mut found = Vec::new();
    for name in names {
        let path = PathBuf::from(name);
        let ok = Command::new(&path)
            .args(["-NoProfile", "-Command", "$PSVersionTable.PSVersion.ToString()"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .ok()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && !found.iter().any(|p: &PathBuf| p == &path) {
            found.push(path);
        }
    }
    found
}

fn write_exec_script(path: &Path, body: &str) {
    fs::write(path, body.as_bytes()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms).unwrap();
    }
}

fn setup_work(work: &Work) {
    fs::create_dir_all(work.root.join("bin")).unwrap();
    fs::create_dir_all(work.root.join("alone")).unwrap();
    fs::create_dir_all(work.root.join("pathbin")).unwrap();
    fs::create_dir_all(work.root.join("many")).unwrap();
    fs::create_dir_all(work.root.join("one")).unwrap();
    fs::create_dir_all(work.root.join("empty")).unwrap();
    fs::create_dir_all(work.root.join("tmp")).unwrap();
    copy_binary(&work.root.join("bin"));
    copy_binary(&work.root.join("pathbin"));
    fs::copy(wrapper_file("dsa.bash"), work.root.join("bin/dsa.bash")).unwrap();
    fs::copy(wrapper_file("dsa.ps1"), work.root.join("bin/dsa.ps1")).unwrap();
    fs::copy(wrapper_file("dsa.bash"), work.root.join("alone/dsa.bash")).unwrap();
    fs::copy(wrapper_file("dsa.ps1"), work.root.join("alone/dsa.ps1")).unwrap();
    fs::write(work.root.join("many/a.txt"), b"a\n").unwrap();
    fs::write(work.root.join("many/b.txt"), b"b\n").unwrap();
    fs::write(work.root.join("many/c.txt"), b"c\n").unwrap();
    fs::write(work.root.join("one/only.txt"), b"one\n").unwrap();
}

#[test]
fn bash_wrapper_lifecycle_and_discovery() {
    let Some(bash) = find_bash() else {
        eprintln!("skipping bash wrapper test: bash not found");
        return;
    };
    let work = Work::new("bash");
    setup_work(&work);
    let script = work.root.join("test_wrapper.sh");
    let body = r#"#!/usr/bin/env bash
set -u
fail() { printf 'bash wrapper test failed: %s\n' "$*" >&2; exit 1; }
root=$1
export TMPDIR="$root/tmp"
. "$root/bin/dsa.bash"
cd "$root" || fail "cd"

out=$(dsa many) || fail "plain dsa failed"
[[ $out == *a.txt* && $out == *b.txt* ]] || fail "plain listing missing files"

a1=keep_a1
_asd_index_var_count=1
dsa many >/dev/null || fail "plain second dsa failed"
[[ $a1 == keep_a1 && $_asd_index_var_count == 1 ]] || fail "plain altered index vars"

dsa -i many >/dev/null || fail "index many failed"
[[ ${_asd_index_var_count:-} == 3 ]] || fail "count after many=${_asd_index_var_count:-}"
[[ -f $a1 && $a1 == */many/a.txt ]] || fail "a1=$a1"
[[ -f $a2 && $a2 == */many/b.txt ]] || fail "a2=$a2"
[[ -f $a3 && $a3 == */many/c.txt ]] || fail "a3=$a3"

dsa --index one >/dev/null || fail "long --index one failed"
[[ $a1 == */one/only.txt ]] || fail "short a1=$a1"
[[ -z ${a2+x} ]] || fail "stale a2 not unset"
[[ -z ${a3+x} ]] || fail "stale a3 not unset"
[[ $_asd_index_var_count == 1 ]] || fail "short count=$_asd_index_var_count"

dsa -c -i many >/dev/null || fail "compact index failed"
[[ $_asd_index_var_count == 3 && $a1 == */many/a.txt ]] || fail "compact index vars"
dsa -j -i one >/dev/null || fail "json index failed"
[[ $_asd_index_var_count == 1 && $a1 == */one/only.txt ]] || fail "json index vars"

dsa -i empty >/dev/null || fail "index empty failed"
[[ -z ${a1+x} && -z ${a2+x} ]] || fail "empty did not clear vars"
[[ $_asd_index_var_count == 0 ]] || fail "empty count=$_asd_index_var_count"

# Failed indexed listing leaves previous variables in place and cleans temp.
dsa -i one >/dev/null || fail "reindex one failed"
code=0
dsa -i no-such-dir >"$root/err.out" 2>"$root/err.err" || code=$?
[[ $code == 1 ]] || fail "missing target code=$code"
[[ ! -s $root/err.out ]] || fail "missing target wrote stdout"
[[ -s $root/err.err ]] || fail "missing target wrote no stderr"
[[ $_asd_index_var_count == 1 && $a1 == */one/only.txt && -z ${a2+x} ]] || fail "failed listing changed vars"
if [[ -n $(find "$TMPDIR" -mindepth 1 -print -quit) ]]; then fail "temp files left after failure"; fi

# Wrapper must not alter exit code, stdout or stderr.
bin="$root/bin/dsa.exe"
[[ -f $bin ]] || bin="$root/bin/dsa"
for args in "-c -j" "no-such-dir"; do
    set -- $args
    dcode=0
    "$bin" "$@" >"$root/direct.out" 2>"$root/direct.err" || dcode=$?
    wcode=0
    dsa "$@" >"$root/wrap.out" 2>"$root/wrap.err" || wcode=$?
    [[ $dcode == $wcode ]] || fail "exit mismatch for $args: $dcode vs $wcode"
    cmp -s "$root/direct.out" "$root/wrap.out" || fail "stdout mismatch for $args"
    cmp -s "$root/direct.err" "$root/wrap.err" || fail "stderr mismatch for $args"
done

# Binary discovered on PATH when not beside the wrapper.
(
    PATH="$root/pathbin:/usr/bin:/bin"
    . "$root/alone/dsa.bash"
    cd "$root" || exit 1
    out=$(dsa one) || exit 1
    [[ $out == *only.txt* ]] || exit 1
) || fail "PATH discovery"

# Missing binary is a clear error and never falls back to shell logic.
code=0
(
    PATH=/usr/bin:/bin
    . "$root/alone/dsa.bash"
    cd "$root" || exit 1
    dsa many >"$root/miss.out" 2>"$root/miss.err"
) || code=$?
[[ $code == 127 ]] || fail "missing binary code=$code"
[[ ! -s $root/miss.out ]] || fail "missing binary wrote stdout"
[[ $(<"$root/miss.err") == "dsa: binary not found beside wrapper or on PATH" ]] ||
    fail "missing binary stderr=$(<"$root/miss.err")"
if [[ -n $(find "$TMPDIR" -mindepth 1 -print -quit) ]]; then fail "temp files left at end"; fi

# dsaup installs under the built binary's own name: a Unix build
# (target/release/dsa, no .exe) must replace install/dsa, not create
# install/dsa.exe and leave the stale dsa for the wrapper to run.
mkdir -p "$root/fakerepo" "$root/fakebin" "$root/install"
printf '[package]\nname = "fake"\n' >"$root/fakerepo/Cargo.toml"
printf 'old\n' >"$root/install/dsa"
cat >"$root/fakebin/cargo" <<'FAKECARGO'
#!/usr/bin/env bash
manifest=${!#}
repo=$(dirname -- "$manifest")
mkdir -p -- "$repo/target/release"
cp -- "$DSA_TEST_BIN" "$repo/target/release/dsa"
chmod +x "$repo/target/release/dsa"
FAKECARGO
chmod +x "$root/fakebin/cargo"
DSA_TEST_BIN=$bin DSA_REPO="$root/fakerepo" DSA_INSTALL_DIR="$root/install" \
    PATH="$root/fakebin:$PATH" dsaup >"$root/dsaup.out" 2>"$root/dsaup.err" ||
    fail "dsaup failed: $(<"$root/dsaup.err")"
[[ -x $root/install/dsa ]] || fail "dsaup did not install dsa"
[[ $(<"$root/install/dsa.bak") == old ]] || fail "dsaup backup missing"
[[ ! -e $root/install/dsa.exe ]] || fail "dsaup created dsa.exe for a Unix build"
[[ $(<"$root/dsaup.out") == dsa\ * ]] || fail "dsaup version output=$(<"$root/dsaup.out")"
echo BASH_WRAPPER_OK
"#;
    write_exec_script(&script, body);
    let output = Command::new(&bash)
        .arg(bash_path(&script))
        .arg(bash_path(&work.root))
        .output()
        .expect("run bash wrapper test");
    assert!(
        output.status.success(),
        "bash wrapper test failed (code {:?})\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("BASH_WRAPPER_OK"),
        "bash wrapper marker missing"
    );
}

#[test]
fn powershell_wrapper_lifecycle_and_discovery() {
    let shells = find_powershells();
    if shells.is_empty() {
        eprintln!("skipping PowerShell wrapper test: no PowerShell found");
        return;
    }
    for shell in shells {
        run_powershell_case(&shell);
    }
}

fn run_powershell_case(shell: &Path) {
    let work = Work::new("ps");
    setup_work(&work);
    let root_str = work.root.to_string_lossy().into_owned();
    let main_script = work.root.join("test_wrapper.ps1");
    let body = r#"param([string]$Root)
function Fail([string]$msg) {
    [Console]::Error.WriteLine("powershell wrapper test failed: $msg")
    exit 1
}
$env:TEMP = Join-Path $Root 'tmp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Path $env:TEMP -Force | Out-Null
. (Join-Path $Root 'bin/dsa.ps1')
Set-Location $Root
$out = (dsa many) -join "`n"
if ($LASTEXITCODE -ne 0) { Fail "plain dsa code=$LASTEXITCODE" }
if ($out -notmatch 'a\.txt' -or $out -notmatch 'b\.txt') { Fail 'plain listing missing files' }

$global:a1 = 'keep_a1'
$global:_asd_index_var_count = 1
dsa many | Out-Null
if ($LASTEXITCODE -ne 0 -or $global:a1 -ne 'keep_a1' -or $global:_asd_index_var_count -ne 1) {
    Fail 'plain altered index vars'
}

dsa -i many | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "index many code=$LASTEXITCODE" }
if ($global:_asd_index_var_count -ne 3) { Fail "count=$($global:_asd_index_var_count)" }
if (-not (Test-Path -LiteralPath $global:a1)) { Fail "a1 missing $($global:a1)" }
if ($global:a1 -notmatch '/many/a\.txt$') { Fail "a1=$($global:a1)" }
if ($global:a2 -notmatch '/many/b\.txt$') { Fail "a2=$($global:a2)" }
if ($global:a3 -notmatch '/many/c\.txt$') { Fail "a3=$($global:a3)" }

dsa --index one | Out-Null
if ($global:_asd_index_var_count -ne 1 -or $global:a1 -notmatch '/one/only\.txt$') {
    Fail 'shorter listing'
}
if (Test-Path variable:global:a2) { Fail 'stale a2 not unset' }
if (Test-Path variable:global:a3) { Fail 'stale a3 not unset' }

dsa -c -i many | Out-Null
if ($global:_asd_index_var_count -ne 3 -or $global:a1 -notmatch '/many/a\.txt$') {
    Fail 'compact index vars'
}
dsa -j -i one | Out-Null
if ($global:_asd_index_var_count -ne 1 -or $global:a1 -notmatch '/one/only\.txt$') {
    Fail 'json index vars'
}

dsa -i empty | Out-Null
if ($global:_asd_index_var_count -ne 0) { Fail "empty count=$($global:_asd_index_var_count)" }
if (Test-Path variable:global:a1) { Fail 'empty did not clear a1' }
if (Test-Path variable:global:a2) { Fail 'empty did not clear a2' }

dsa -i one | Out-Null
$oldCode = $LASTEXITCODE
dsa -i no-such-dir 2>$null | Out-Null
$code = $LASTEXITCODE
if ($oldCode -ne 0 -or $code -ne 1) { Fail "failed listing code=$code" }
if ($global:_asd_index_var_count -ne 1 -or $global:a1 -notmatch '/one/only\.txt$') {
    Fail 'failed listing changed vars'
}
if (Test-Path variable:global:a2) { Fail 'failed listing created a2' }
$left = @(Get-ChildItem -LiteralPath $env:TEMP -ErrorAction SilentlyContinue)
if ($left.Count -gt 0) { Fail "temp files left: $($left.FullName -join ',')" }

# PATH discovery when the wrapper is not beside the binary.
$env:PATH = (Join-Path $Root 'pathbin') + [IO.Path]::PathSeparator + $env:PATH
. (Join-Path $Root 'alone/dsa.ps1')
$out = (dsa one) -join "`n"
if ($LASTEXITCODE -ne 0 -or $out -notmatch 'only\.txt') { Fail 'PATH discovery' }
Write-Output 'POWERSHELL_WRAPPER_OK'
"#;
    fs::write(&main_script, body.as_bytes()).unwrap();
    let output = Command::new(shell)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&main_script)
        .arg("-Root")
        .arg(&root_str)
        .output()
        .expect("run powershell wrapper test");
    assert!(
        output.status.success(),
        "PowerShell wrapper test failed for {:?} (code {:?})\nstdout:\n{}\nstderr:\n{}",
        shell,
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("POWERSHELL_WRAPPER_OK"),
        "PowerShell wrapper marker missing"
    );

    // Missing binary: clear stderr, exit code 127, no stdout/fallback.
    let missing_script = work.root.join("missing.ps1");
    fs::write(
        &missing_script,
        b"param([string]$Root)\n. (Join-Path $Root 'alone/dsa.ps1')\nSet-Location $Root\ndsa many\nexit $LASTEXITCODE\n",
    )
    .unwrap();
    // PATH without the dsa binary, but still able to launch the shell.
    let minimal_path = if cfg!(windows) {
        let system_root =
            std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        format!(r"{}\System32;{}\", system_root, system_root)
    } else {
        // Keep the shell's own directory (pwsh may live in
        // /usr/local/bin on macOS) plus the system basics.
        let shell_dir = std::env::var_os("PATH")
            .and_then(|paths| {
                std::env::split_paths(&paths).find(|dir| dir.join(shell).is_file())
            })
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("{shell_dir}:/usr/bin:/bin")
    };
    let output = Command::new(shell)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&missing_script)
        .arg("-Root")
        .arg(&root_str)
        .env("PATH", minimal_path)
        .output()
        .expect("run powershell missing test");
    assert_eq!(
        output.status.code(),
        Some(127),
        "PowerShell missing binary exit code, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "missing binary wrote stdout");
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .trim()
            .contains("dsa: binary not found beside wrapper or on PATH"),
        "missing binary stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // Exit code and stderr are untouched for success-side errors.
    for (label, args) in [
        ("usage", vec!["-c", "-j"]),
        ("missing", vec!["no-such-dir"]),
    ] {
        let direct_script = work.root.join(format!("direct_{}.ps1", label));
        let wrap_script = work.root.join(format!("wrap_{}.ps1", label));
        let args_ps = args
            .iter()
            .map(|a| format!("'{}'", a))
            .collect::<Vec<_>>()
            .join(" ");
        fs::write(
            &direct_script,
            format!(
                "param([string]$Root)\nSet-Location $Root\n& (Join-Path $Root 'bin/{}') {}\nexit $LASTEXITCODE\n",
                if cfg!(windows) { "dsa.exe" } else { "dsa" },
                args_ps
            )
            .as_bytes(),
        )
        .unwrap();
        fs::write(
            &wrap_script,
            format!(
                "param([string]$Root)\nSet-Location $Root\n. (Join-Path $Root 'bin/dsa.ps1')\ndsa {}\nexit $LASTEXITCODE\n",
                args_ps
            )
            .as_bytes(),
        )
        .unwrap();
        let run = |script: &Path| {
            Command::new(shell)
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(script)
                .arg("-Root")
                .arg(&root_str)
                .output()
                .expect("run powershell error comparison")
        };
        let direct = run(&direct_script);
        let wrapped = run(&wrap_script);
        assert_eq!(
            wrapped.status.code(),
            direct.status.code(),
            "PowerShell {} exit mismatch",
            label
        );
        assert_eq!(
            wrapped.stdout, direct.stdout,
            "PowerShell {} stdout mismatch",
            label
        );
        assert_eq!(
            wrapped.stderr, direct.stderr,
            "PowerShell {} stderr mismatch",
            label
        );
    }
}
