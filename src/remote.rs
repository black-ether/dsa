use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRepo {
    pub owner: String,
    pub repo: String,
}

impl RemoteRepo {
    pub fn slug(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }

    pub fn clone_url(&self) -> String {
        format!("https://github.com/{}/{}.git", self.owner, self.repo)
    }
}

fn valid_component(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && !part.starts_with('-')
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn split_repo_path(rest: &str) -> Option<RemoteRepo> {
    let rest = rest.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if !valid_component(owner) || !valid_component(repo) {
        return None;
    }
    Some(RemoteRepo {
        owner: owner.to_string(),
        repo: repo.to_string(),
    })
}

/// Parse a shorthand `owner/repo` or a GitHub URL.
pub fn parse_github(raw: &str) -> Option<RemoteRepo> {
    if raw.is_empty() {
        return None;
    }
    for prefix in [
        "https://github.com/",
        "http://github.com/",
        "https://www.github.com/",
        "http://www.github.com/",
        "git://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
        "github.com/",
        "www.github.com/",
    ] {
        if let Some(rest) = raw.strip_prefix(prefix) {
            return split_repo_path(rest);
        }
    }
    if raw.contains(':') || raw.contains('\\') {
        return None;
    }
    split_repo_path(raw)
}

/// Root of the dsa checkout / install, where the shared `temp/` lives.
pub fn repo_root() -> PathBuf {
    if let Some(explicit) = env::var_os("DSA_REPO") {
        if !explicit.is_empty() {
            return PathBuf::from(explicit);
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if manifest.is_dir() {
        return manifest;
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.is_dir() {
                return dir.to_path_buf();
            }
        }
    }
    env::temp_dir().join("dsa")
}

pub fn cache_root() -> PathBuf {
    repo_root().join("temp")
}

fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// Return the cached clone for `spec`, cloning it once into `temp/`.
pub fn ensure_repo(spec: &RemoteRepo) -> Result<PathBuf, String> {
    ensure_repo_in(&cache_root(), spec)
}

fn ensure_repo_in(root: &Path, spec: &RemoteRepo) -> Result<PathBuf, String> {
    let dest = root.join(&spec.owner).join(&spec.repo);
    if dest.is_dir() {
        return Ok(dest);
    }
    if dest.exists() {
        return Err(format!(
            "could not clone github.com/{}: cache path {} is not a directory",
            spec.slug(),
            dest.display()
        ));
    }
    let parent = dest.parent().unwrap_or(root);
    fs::create_dir_all(parent).map_err(|err| {
        format!(
            "could not clone github.com/{}: cannot create {}: {}",
            spec.slug(),
            parent.display(),
            err
        )
    })?;
    let staging = parent.join(format!(
        ".{}.{}-{}.tmp",
        spec.repo,
        std::process::id(),
        timestamp()
    ));
    let output = Command::new("git")
        .arg("clone")
        .arg("--quiet")
        .arg("--depth")
        .arg("1")
        .arg(spec.clone_url())
        .arg(&staging)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| {
            format!(
                "could not clone github.com/{}: could not run git: {}",
                spec.slug(),
                err
            )
        })?;
    if !output.status.success() {
        let _ = fs::remove_dir_all(&staging);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(format!(
            "could not clone github.com/{}{}",
            spec.slug(),
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {}", detail)
            }
        ));
    }
    match fs::rename(&staging, &dest) {
        Ok(()) => Ok(dest),
        Err(_) if dest.is_dir() => {
            let _ = fs::remove_dir_all(&staging);
            Ok(dest)
        }
        Err(err) => {
            let _ = fs::remove_dir_all(&staging);
            Err(format!(
                "could not clone github.com/{}: cannot move clone into {}: {}",
                spec.slug(),
                dest.display(),
                err
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(owner: &str, name: &str) -> RemoteRepo {
        RemoteRepo {
            owner: owner.to_string(),
            repo: name.to_string(),
        }
    }

    #[test]
    fn parses_github_shorthand_and_urls() {
        let want = repo("black-ether", "repoo");
        assert_eq!(parse_github("black-ether/repoo"), Some(want.clone()));
        assert_eq!(parse_github("black-ether/repoo/"), Some(want.clone()));
        assert_eq!(parse_github("black-ether/repoo.git"), Some(want.clone()));
        assert_eq!(
            parse_github("https://github.com/black-ether/repoo"),
            Some(want.clone())
        );
        assert_eq!(
            parse_github("https://github.com/black-ether/repoo.git"),
            Some(want.clone())
        );
        assert_eq!(
            parse_github("git@github.com:black-ether/repoo.git"),
            Some(want.clone())
        );
        assert_eq!(want.clone_url(), "https://github.com/black-ether/repoo.git");
    }

    #[test]
    fn rejects_non_repo_targets() {
        for raw in [
            "",
            "repoo",
            "./black-ether/repoo",
            "/black-ether/repoo",
            "black-ether/repoo/sub",
            "black-ether//repoo",
            "../repoo",
            "black-ether/-repoo",
            "a b/c",
            r"black-ether\repoo",
            "https://gitlab.com/black-ether/repoo",
            "C:/Users/ncode/scripts/dsa",
        ] {
            assert_eq!(parse_github(raw), None, "should reject {:?}", raw);
        }
    }

    #[test]
    fn existing_cache_directory_is_reused_without_cloning() {
        let base = env::temp_dir().join(format!(
            "dsa-remote-test-{}-{}",
            std::process::id(),
            timestamp()
        ));
        let spec = repo("black-ether", "repoo");
        let cached = base.join("black-ether").join("repoo");
        fs::create_dir_all(&cached).unwrap();
        fs::write(cached.join("README.md"), "cached\n").unwrap();
        let found = ensure_repo_in(&base, &spec).expect("reuse cache");
        assert_eq!(found, cached);
        assert!(found.join("README.md").is_file());
        let _ = fs::remove_dir_all(&base);
    }
}
