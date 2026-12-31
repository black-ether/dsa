// Prototype: `dsa repo [PATH|owner/repo|github-url]`
// One-screen repo summary: latest branch, age, total commits,
// busiest day, and the 10 most recent commits on the latest branch.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::remote;

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

fn compact_age(rel: &str) -> String {
    // "2 hours ago" -> "2h ago", "3 weeks ago" -> "3w ago"
    let mut parts = rel.split_whitespace();
    let (Some(n), Some(unit)) = (parts.next(), parts.next()) else {
        return rel.to_string();
    };
    let u = match unit {
        "second" | "seconds" => "s",
        "minute" | "minutes" => "m",
        "hour" | "hours" => "h",
        "day" | "days" => "d",
        "week" | "weeks" => "w",
        "month" | "months" => "mo",
        "year" | "years" => "y",
        _ => return rel.to_string(),
    };
    format!("{n}{u} ago")
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Full-history clone for remote repos (the shared cache is depth-1,
/// which cannot answer age/total/busiest-day). Cached under
/// temp/repo-view/<owner>/<repo>, fetched on reuse.
fn ensure_full(spec: &remote::RemoteRepo) -> Result<PathBuf, String> {
    let dest = remote::cache_root()
        .join("repo-view")
        .join(&spec.owner)
        .join(&spec.repo);
    if dest.join(".git").is_dir() {
        let _ = git(&dest, &["fetch", "--quiet", "origin",
            "+refs/heads/*:refs/remotes/origin/*"]);
        return Ok(dest);
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let status = Command::new("git")
        .args(["clone", "--quiet", &spec.clone_url()])
        .arg(&dest)
        .status()
        .map_err(|e| format!("git clone failed: {e}"))?;
    if !status.success() {
        return Err(format!("could not clone github.com/{}", spec.slug()));
    }
    Ok(dest)
}

pub fn run(arg: Option<&str>) -> i32 {
    let (dir, slug) = match arg {
        None => (PathBuf::from("."), None),
        Some(raw) if Path::new(raw).exists() => (PathBuf::from(raw), None),
        Some(raw) => match remote::parse_github(raw) {
            Some(spec) => match ensure_full(&spec) {
                Ok(d) => (d, Some(spec.slug())),
                Err(e) => {
                    eprintln!("dsa: {e}");
                    return 1;
                }
            },
            None => {
                eprintln!("dsa: repo: not a path or github repo: {raw}");
                return 2;
            }
        },
    };

    let Some(top) = git(&dir, &["rev-parse", "--show-toplevel"]) else {
        eprintln!("dsa: repo: not a git repository: {}", dir.display());
        return 1;
    };
    let top = PathBuf::from(top);
    let name = top
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| top.display().to_string());
    let slug = slug.or_else(|| {
        git(&top, &["remote", "get-url", "origin"])
            .and_then(|u| remote::parse_github(u.trim()))
            .map(|s| s.slug())
    });

    // Latest-commit branch across local + origin refs (local wins ties
    // by name dedupe; origin/HEAD filtered).
    let refs = git(&top, &[
        "for-each-ref", "--sort=-committerdate",
        "--format=%(refname:short)%09%(objectname:short)%09%(committerdate:relative)",
        "refs/heads", "refs/remotes/origin",
    ]).unwrap_or_default();
    let mut seen: Vec<String> = Vec::new();
    let mut latest: Option<(String, String, String, String)> = None;
    let mut main_hash: Option<String> = None;
    for line in refs.lines() {
        let mut f = line.split('\t');
        let (Some(rname), Some(hash), Some(rel)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        let short = rname.strip_prefix("origin/").unwrap_or(rname);
        if short == "HEAD" || seen.iter().any(|s| s == short) {
            continue;
        }
        seen.push(short.to_string());
        if short == "main" {
            main_hash = Some(hash.to_string());
        }
        if latest.is_none() {
            latest = Some((short.to_string(), hash.to_string(), compact_age(rel), rname.to_string()));
        }
    }
    let Some((branch, hash, age, branch_ref)) = latest else {
        eprintln!("dsa: repo: no branches found");
        return 1;
    };

    // Age from earliest commit on any ref; total + busiest day from
    // committer dates across all refs.
    let dates = git(&top, &["log", "--all", "--date=short", "--format=%cd %ct"])
        .unwrap_or_default();
    let mut per_day: HashMap<&str, u64> = HashMap::new();
    let mut total: u64 = 0;
    let mut first = "";
    let mut first_ts: i64 = i64::MAX;
    for line in dates.lines() {
        let mut f = line.split_whitespace();
        let (Some(d), Some(ts)) = (f.next(), f.next()) else { continue };
        if let Ok(ts) = ts.parse::<i64>() {
            first_ts = first_ts.min(ts);
        }
        *per_day.entry(d).or_default() += 1;
        total += 1;
        if first.is_empty() || d < first {
            first = d;
        }
    }
    let (busy_day, busy_count) = per_day
        .iter()
        .max_by_key(|(_, c)| **c)
        .map(|(d, c)| (*d, *c))
        .unwrap_or(("", 0));
    let age_days = Some(first_ts).filter(|t| *t != i64::MAX).map(|first_ts| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(first_ts);
        ((now - first_ts) / 86_400).max(0)
    })
    .unwrap_or(0);

    let pretty = |iso: &str| -> String {
        // 2026-12-08 -> Dec 8, 2026
        const M: [&str; 12] = ["Jan","Feb","Mar","Apr","May","Jun",
                               "Jul","Aug","Sep","Oct","Nov","Dec"];
        let mut p = iso.split('-');
        match (p.next(), p.next(), p.next()) {
            (Some(y), Some(m), Some(d)) => {
                let mi: usize = m.parse().unwrap_or(1);
                format!("{} {}, {}", M[(mi - 1).min(11)], d.trim_start_matches('0'), y)
            }
            _ => iso.to_string(),
        }
    };

    // Build once, write once: a closed pipe (head/less) exits quietly
    // instead of panicking in println!.
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "{name}");
    match (&slug, &main_hash) {
        (Some(s), Some(m)) if branch != "main" => {
            let _ = writeln!(out, "{s} \u{b7} {branch} @ {hash} \u{b7} {age} \u{b7} latest-commit branch; main @ {m}");
        }
        (Some(s), _) => {
            let _ = writeln!(out, "{s} \u{b7} {branch} @ {hash} \u{b7} {age}");
        }
        (None, Some(m)) if branch != "main" => {
            let _ = writeln!(out, "{branch} @ {hash} \u{b7} {age} \u{b7} latest-commit branch; main @ {m}");
        }
        (None, _) => {
            let _ = writeln!(out, "{branch} @ {hash} \u{b7} {age}");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "REPO AGE {age_days}days (since {})", pretty(first));
    let _ = writeln!(out);
    let _ = writeln!(out, "TOTAL COMMITS (ALL BRANCHES)");
    let _ = writeln!(out, "{}", thousands(total));
    let _ = writeln!(out);
    let _ = writeln!(out, "MOST COMMITS IN A DAY");
    let _ = writeln!(out, "{busy_count} ({})", pretty(busy_day));
    let _ = writeln!(out);
    let _ = writeln!(out, "10 most recent commits \u{2014} {branch}");
    let log = git(&top, &[
        "log", "-10", "--format=%h%x09%s%x09%cr", &branch_ref,
    ]).unwrap_or_default();
    for line in log.lines() {
        let mut f = line.split('\t');
        if let (Some(h), Some(subject), Some(rel)) = (f.next(), f.next(), f.next()) {
            let _ = writeln!(out, "{h}");
            let _ = writeln!(out, "{subject} {}", compact_age(rel));
        }
    }
    use std::io::Write as _;
    let _ = std::io::stdout().write_all(out.as_bytes());
    0
}
