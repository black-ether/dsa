use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;

fn target_triple() -> Option<&'static str> {
    match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => Some("x86_64-pc-windows-msvc"),
        ("linux", "x86_64") => Some("x86_64-unknown-linux-gnu"),
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        _ => None,
    }
}

fn asset_name(version: &str, triple: &str) -> String {
    if triple.contains("windows") {
        format!("dsa-{}-{}.zip", version, triple)
    } else {
        format!("dsa-{}-{}.tar.gz", version, triple)
    }
}

fn parse_tag(json: &str) -> Option<String> {
    let tag_re = Regex::new(r#""tag_name"\s*:\s*"v?([^"]+)""#).ok()?;
    Some(tag_re.captures(json)?.get(1)?.as_str().to_string())
}

fn find_asset_url(json: &str, version: &str, triple: &str) -> Option<String> {
    let wanted = asset_name(version, triple);
    let url_re = Regex::new(r#""browser_download_url"\s*:\s*"([^"]+)""#).ok()?;
    for caps in url_re.captures_iter(json) {
        let url = &caps[1];
        if url.rsplit('/').next() == Some(wanted.as_str()) {
            return Some(url.to_string());
        }
    }
    None
}

#[cfg(test)]
fn parse_latest_release(json: &str) -> Option<(String, String)> {
    let version = parse_tag(json)?;
    let triple = target_triple()?;
    let url = find_asset_url(json, &version, triple)?;
    Some((version, url))
}

fn curl(args: &[&str]) -> io::Result<std::process::Output> {
    Command::new("curl")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
}

fn fetch_text(url: &str) -> Result<String, String> {
    let output = curl(&[
        "-fsSL",
        "--connect-timeout",
        "10",
        "--max-time",
        "60",
        url,
    ])
    .map_err(|e| format!("could not run curl: {}", e))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "could not fetch release metadata ({})",
            err.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let dest_s = dest.to_string_lossy().into_owned();
    let output = curl(&[
        "-fsSL",
        "--connect-timeout",
        "10",
        "--max-time",
        "120",
        "-o",
        &dest_s,
        url,
    ])
    .map_err(|e| format!("could not run curl: {}", e))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("could not download update ({})", err.trim()));
    }
    Ok(())
}

fn run_extract(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn extract(archive: &Path, dest: &Path, is_zip: bool) -> Result<(), String> {
    let archive_s = archive.to_string_lossy().into_owned();
    let dest_s = dest.to_string_lossy().into_owned();
    let ok = if is_zip {
        #[cfg(windows)]
        {
            let script = format!(
                "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                archive_s.replace('\'', "''"),
                dest_s.replace('\'', "''")
            );
            run_extract(
                "powershell.exe",
                &["-NoProfile", "-NonInteractive", "-Command", &script],
            ) || run_extract("tar", &["-xf", &archive_s, "-C", &dest_s])
        }
        #[cfg(not(windows))]
        {
            run_extract("unzip", &["-q", &archive_s, "-d", &dest_s])
        }
    } else {
        run_extract("tar", &["-xzf", &archive_s, "-C", &dest_s])
    };
    if ok {
        Ok(())
    } else {
        Err("could not extract update archive".to_string())
    }
}

fn find_binary(dir: &Path, file_name: &str) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let rd = fs::read_dir(&cur).ok()?;
        for item in rd.flatten() {
            let path = item.path();
            let ft = match item.file_type() {
                Ok(ft) => ft,
                Err(_) => continue,
            };
            if ft.is_dir() {
                stack.push(path);
            } else if path.file_name().and_then(|n| n.to_str()) == Some(file_name) {
                return Some(path);
            }
        }
    }
    None
}

fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

#[cfg(unix)]
fn install_binary(new_bin: &Path, current: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let sibling = current.with_file_name(format!(
        ".dsa-update-{}-{}.new",
        std::process::id(),
        timestamp()
    ));
    fs::copy(new_bin, &sibling)?;
    let mut perms = fs::metadata(&sibling)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&sibling, perms)?;
    match fs::rename(&sibling, current) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = fs::remove_file(&sibling);
            Err(err)
        }
    }
}

#[cfg(windows)]
fn install_binary(new_bin: &Path, current: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    let sibling = current.with_file_name(format!(
        ".dsa-update-{}-{}.new.exe",
        std::process::id(),
        timestamp()
    ));
    fs::copy(new_bin, &sibling)?;
    match fs::rename(&sibling, current) {
        Ok(()) => return Ok(()),
        Err(_) => {}
    }
    // A running Windows executable cannot be replaced directly. Ask a
    // detached PowerShell helper to move the new binary into place
    // after this process exits.
    let helper = sibling.with_extension("update.ps1");
    let script = format!(
        "Start-Sleep -Milliseconds 800\nMove-Item -LiteralPath '{}' -Destination '{}' -Force\nRemove-Item -LiteralPath '{}' -Force -ErrorAction SilentlyContinue\n",
        sibling.to_string_lossy().replace('\'', "''"),
        current.to_string_lossy().replace('\'', "''"),
        helper.to_string_lossy().replace('\'', "''")
    );
    fs::write(&helper, script)?;
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&helper)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()?;
    Ok(())
}

pub fn run() -> i32 {
    let triple = match target_triple() {
        Some(t) => t,
        None => {
            eprintln!(
                "dsa: update is not available for {}/{}",
                env::consts::OS,
                env::consts::ARCH
            );
            return 1;
        }
    };
    let api_url = env::var("DSA_UPDATE_API_URL")
        .unwrap_or_else(|_| "https://api.github.com/repos/black-ether/dsa/releases/latest".to_string());
    let metadata = match fetch_text(&api_url) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("dsa: update failed: {}", err);
            return 1;
        }
    };
    let version = match parse_tag(&metadata) {
        Some(v) => v,
        None => {
            eprintln!("dsa: update failed: could not parse latest release version");
            return 1;
        }
    };
    let current_version = env!("CARGO_PKG_VERSION");
    if version == current_version {
        println!("dsa: already up to date ({})", current_version);
        return 0;
    }
    let url = match find_asset_url(&metadata, &version, triple) {
        Some(u) => u,
        None => {
            eprintln!("dsa: update failed: no release asset for {}", triple);
            return 1;
        }
    };
    let is_zip = triple.contains("windows");
    let archive_name = asset_name(&version, triple);
    let temp = env::temp_dir().join(format!(
        "dsa-update-{}-{}",
        std::process::id(),
        timestamp()
    ));
    if let Err(err) = fs::create_dir_all(&temp) {
        eprintln!("dsa: update failed: {}", err);
        return 1;
    }
    let archive = temp.join(&archive_name);
    if let Err(err) = download(&url, &archive) {
        let _ = fs::remove_dir_all(&temp);
        eprintln!("dsa: update failed: {}", err);
        return 1;
    }
    let extract_dir = temp.join("extract");
    if let Err(err) = fs::create_dir_all(&extract_dir) {
        let _ = fs::remove_dir_all(&temp);
        eprintln!("dsa: update failed: {}", err);
        return 1;
    }
    if let Err(err) = extract(&archive, &extract_dir, is_zip) {
        let _ = fs::remove_dir_all(&temp);
        eprintln!("dsa: update failed: {}", err);
        return 1;
    }
    let bin_name = if cfg!(windows) { "dsa.exe" } else { "dsa" };
    let new_bin = match find_binary(&extract_dir, bin_name) {
        Some(p) => p,
        None => {
            let _ = fs::remove_dir_all(&temp);
            eprintln!("dsa: update failed: archive did not contain {}", bin_name);
            return 1;
        }
    };
    let current = match env::current_exe() {
        Ok(p) => p,
        Err(err) => {
            let _ = fs::remove_dir_all(&temp);
            eprintln!("dsa: update failed: {}", err);
            return 1;
        }
    };
    if let Err(err) = install_binary(&new_bin, &current) {
        let _ = fs::remove_dir_all(&temp);
        eprintln!("dsa: update failed: {}", err);
        return 1;
    }
    let _ = fs::remove_dir_all(&temp);
    println!("dsa: updated to {} ({})", version, current.display());
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_names_match_plan() {
        assert_eq!(
            asset_name("0.1.0", "x86_64-pc-windows-msvc"),
            "dsa-0.1.0-x86_64-pc-windows-msvc.zip"
        );
        assert_eq!(
            asset_name("0.1.0", "x86_64-unknown-linux-gnu"),
            "dsa-0.1.0-x86_64-unknown-linux-gnu.tar.gz"
        );
        assert_eq!(
            asset_name("0.1.0", "aarch64-apple-darwin"),
            "dsa-0.1.0-aarch64-apple-darwin.tar.gz"
        );
        assert_eq!(
            asset_name("0.1.0", "x86_64-apple-darwin"),
            "dsa-0.1.0-x86_64-apple-darwin.tar.gz"
        );
    }

    #[test]
    fn latest_release_json_selects_platform_asset() {
        let triple = match target_triple() {
            Some(t) => t,
            None => return,
        };
        let asset = asset_name("9.9.9", triple);
        let json = format!(
            r#"{{"tag_name":"v9.9.9","assets":[{{"browser_download_url":"https://example.test/other.zip"}},{{"browser_download_url":"https://example.test/{}"}}]}}"#,
            asset
        );
        let (ver, url) = parse_latest_release(&json).expect("parse release");
        assert_eq!(ver, "9.9.9");
        assert!(url.ends_with(&asset));
    }
}
