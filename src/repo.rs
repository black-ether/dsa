// Prototype: `dsa repo [PATH|owner/repo|github-url]`
// One-screen repo summary: latest branch, age, total commits,
// busiest day, and the 10 most recent commits on the latest branch.

use std::collections::BTreeMap;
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
    match &slug {
        Some(s) => {
            let _ = writeln!(out, "{s} \u{b7} {branch} @ {hash} \u{b7} {age}");
        }
        None => {
            let _ = writeln!(out, "{name} \u{b7} {branch} @ {hash} \u{b7} {age}");
        }
    }
    if branch != "main" {
        if let Some(m) = &main_hash {
            let _ = writeln!(out, "main @ {m}");
        }
    }
    let _ = writeln!(out, "REPO AGE {age_days}days (since {})", pretty(first));
    let _ = writeln!(out, "TOTAL COMMITS (ALL BRANCHES) {}", thousands(total));
    let _ = writeln!(out, "MOST COMMITS IN A DAY {busy_count} ({})", pretty(busy_day));
    let _ = writeln!(out);
    let _ = writeln!(out, "10 most recent commits \u{2014} {branch}");
    let log = git(&top, &[
        "log", "-10", "--format=%h%x09%s%x09%cr", &branch_ref,
    ]).unwrap_or_default();
    for line in log.lines() {
        let mut f = line.split('\t');
        if let (Some(h), Some(subject), Some(rel)) = (f.next(), f.next(), f.next()) {
            let _ = writeln!(out, "{h} {subject} {}", compact_age(rel));
        }
    }
    let _ = writeln!(out);
    out.push_str(&branch_tree(&top));
    use std::io::Write as _;
    let _ = std::io::stdout().write_all(out.as_bytes());
    0
}

struct Branch {
    name: String,
    hash: String,
    subject: String,
    current: bool,
    ahead: usize,
    behind: usize,
    merged: bool,
    age: String,
}


fn branch_tree(dir: &Path) -> String {

    let default = git(dir, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .map(|s| s.trim().trim_start_matches("origin/").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "main".to_string());
    let current = git(dir, &["branch", "--show-current"]).unwrap_or_default();
    let current = current.trim().to_string();

    let Some(refs) = git(dir, &[
        "for-each-ref", "--format=%(refname:short)%09%(objectname:short)%09%(committerdate:relative)%09%(subject)",
        "refs/heads", "refs/remotes/origin",
    ]) else {
        return String::new();
    };
    let merged: Vec<String> = git(dir, &["branch", "--merged", &default])
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().trim_start_matches("* ").to_string())
        .collect();

    let mut seen: BTreeMap<String, Branch> = BTreeMap::new();
    for line in refs.lines() {
        let mut parts = line.splitn(4, '\t');
        let (Some(raw), Some(hash), Some(age), Some(subject)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
        let name = raw.strip_prefix("origin/").unwrap_or(raw).to_string();
        if name == "HEAD" || raw == "origin" || raw == "origin/HEAD" || seen.contains_key(&name) {
            continue;
        }
        let (ahead, behind) = if name == default {
            (0, 0)
        } else {
            git(dir, &["rev-list", "--left-right", "--count", &format!("{default}...{raw}")])
                .and_then(|s| {
                    let mut it = s.split_whitespace();
                    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
                })
                .map(|(b, a)| (a, b))
                .unwrap_or((0, 0))
        };
        seen.insert(name.clone(), Branch {
            current: name == current,
            merged: merged.contains(&name),
            name,
            hash: hash.to_string(),
            subject: subject.to_string(),
            ahead,
            behind,
            age: age.replace(" ago", "").replace(" seconds", "s").replace(" second", "s").replace(" minutes", "m").replace(" minute", "m").replace(" hours", "h").replace(" hour", "h").replace(" days", "d").replace(" day", "d").replace(" weeks", "w").replace(" week", "w").replace(" months", "mo").replace(" month", "mo").replace(" years", "y").replace(" year", "y") + " ago",
        });
    }

    // Tree: default branch is the trunk line; others group by prefix.
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "branches (default: {default})");
    let mut groups: BTreeMap<String, Vec<&Branch>> = BTreeMap::new();
    for b in seen.values() {
        if b.name == default {
            continue;
        }
        let group = b.name.split('/').next().unwrap_or("").to_string();
        groups.entry(group).or_default().push(b);
    }
    let render = |b: &Branch| -> String {
        let star = if b.current { "* " } else { "" };
        let mut note = String::new();
        if b.ahead > 0 { note += &format!(" ↑{}", b.ahead); }
        if b.behind > 0 { note += &format!(" ↓{}", b.behind); }
        if b.merged && b.name != default { note += " merged"; }
        format!("{star}{}  {}{note} {}", b.name, b.hash, b.age)
    };
    if let Some(b) = seen.get(&default) {
        let _ = writeln!(out, "├── {}", render(b));
        let _ = writeln!(out, "│   {}", b.subject);
    }
    let group_count = groups.len();
    for (i, (group, branches)) in groups.iter().enumerate() {
        let last_group = i + 1 == group_count;
        let elbow = if last_group { "╰──" } else { "├──" };
        let stem = if last_group { "    " } else { "│   " };
        if branches.len() == 1 && !branches[0].name.contains('/') {
            let _ = writeln!(out, "{elbow} {}", render(branches[0]));
            let _ = writeln!(out, "{}    {}", if last_group { " " } else { "│" }, branches[0].subject);
            continue;
        }
        let _ = writeln!(out, "{elbow} {group}/");
        for (j, b) in branches.iter().enumerate() {
            let e = if j + 1 == branches.len() { "╰──" } else { "├──" };
            let _ = writeln!(out, "{stem}{e} {}", render(b));
            let _ = writeln!(out, "{stem}{} {}", if j + 1 == branches.len() { "    " } else { "│   " }, b.subject);
        }
    }
    out
}
