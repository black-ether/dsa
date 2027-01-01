// Prototype: `dsa repo [PATH|owner/repo|github-url]`
// One-screen repo summary: latest branch, age, stars, total commits,
// busiest day, first/latest GitHub release, latest CI run, and the
// 10 most recent commits on the latest branch.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use unicode_width::UnicodeWidthStr;

use crate::colors::Colors;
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

/// Jo's repo-view palette. Colour only on a real terminal:
/// piped/agent output and NO_COLOR stay byte-for-byte plain,
/// through the same gating as the tree views.
#[derive(Clone, Copy)]
struct Palette {
    enabled: bool,
    width: usize,
}

impl Palette {
    fn for_stdout() -> Self {
        let enabled = Colors::for_stdout(false).enabled;
        Self {
            enabled,
            width: if enabled { terminal_width() } else { 0 },
        }
    }

    #[cfg(test)]
    fn plain() -> Self {
        Self {
            enabled: false,
            width: 0,
        }
    }

    fn paint(&self, code: &str, text: &str) -> String {
        if self.enabled {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    /// White bold text on a dark green bar (256-colour 22, the
    /// standard green background read too bright), padded to the
    /// terminal width.
    fn bar(&self, text: &str) -> String {
        if !self.enabled {
            return text.to_string();
        }
        let pad = self.width.saturating_sub(UnicodeWidthStr::width(text));
        self.paint("1;97;48;5;22", &format!("{text}{}", " ".repeat(pad)))
    }

    fn label(&self, text: &str) -> String {
        self.paint("1;32", text) // bold green
    }

    fn pink(&self, text: &str) -> String {
        self.paint("38;5;213", text)
    }

    fn gray(&self, text: &str) -> String {
        self.paint("90", text)
    }

    fn green(&self, text: &str) -> String {
        self.paint("92", text) // bright green: commit messages
    }

    fn dark_green(&self, text: &str) -> String {
        self.paint("38;5;28", text) // dark green: hashes
    }

    fn white(&self, text: &str) -> String {
        self.paint("97", text)
    }

    fn yellow(&self, text: &str) -> String {
        self.paint("1;33", text) // bold yellow: the default branch
    }

    fn dark_gray(&self, text: &str) -> String {
        self.paint("38;5;240", text)
    }
}

/// Branch age colour: fresh (within 3 days) green, older dark gray.
fn branch_age_code(ts: i64, now: i64) -> &'static str {
    if now - ts <= 3 * 86_400 {
        "92"
    } else {
        "38;5;240"
    }
}

fn terminal_width() -> usize {
    if let Ok(raw) = std::env::var("COLUMNS") {
        if let Ok(v) = raw.trim().parse::<usize>() {
            if v > 0 {
                return v;
            }
        }
    }
    #[cfg(windows)]
    if let Some(v) = windows_console_width() {
        return v;
    }
    #[cfg(unix)]
    if let Some(v) = unix_terminal_width() {
        return v;
    }
    if let Ok(output) = Command::new("tput")
        .arg("cols")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        if let Ok(v) = text.trim().parse::<usize>() {
            if v > 0 {
                return v;
            }
        }
    }
    80
}

#[cfg(unix)]
fn unix_terminal_width() -> Option<usize> {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Winsize {
        row: u16,
        col: u16,
        xpixel: u16,
        ypixel: u16,
    }
    extern "C" {
        fn ioctl(fd: i32, request: u64, ...) -> i32;
    }
    #[cfg(target_os = "macos")]
    const TIOCGWINSZ: u64 = 0x4008_7468;
    #[cfg(not(target_os = "macos"))]
    const TIOCGWINSZ: u64 = 0x5413;
    let mut size = Winsize::default();
    // SAFETY: size is a valid winsize buffer for TIOCGWINSZ on stdout.
    let rc = unsafe { ioctl(1, TIOCGWINSZ, &mut size as *mut Winsize) };
    if rc == 0 && size.col > 0 {
        Some(size.col as usize)
    } else {
        None
    }
}

#[cfg(windows)]
fn windows_console_width() -> Option<usize> {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Coord {
        x: i16,
        y: i16,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct SmallRect {
        left: i16,
        top: i16,
        right: i16,
        bottom: i16,
    }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct ConsoleScreenBufferInfo {
        size: Coord,
        cursor: Coord,
        attributes: u16,
        window: SmallRect,
        max_window_size: Coord,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> *mut c_void;
        fn GetConsoleScreenBufferInfo(
            h_console_output: *mut c_void,
            info: *mut ConsoleScreenBufferInfo,
        ) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5; // -11 as DWORD
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() || handle as isize == -1 {
            return None;
        }
        let mut info = ConsoleScreenBufferInfo::default();
        if GetConsoleScreenBufferInfo(handle, &mut info) == 0 {
            return None;
        }
        let width = i32::from(info.window.right) - i32::from(info.window.left) + 1;
        if width > 0 {
            Some(width as usize)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Release {
    tag: String,
    published_ts: i64,
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse a GitHub `published_at` timestamp (`2026-12-13T01:02:03Z`).
fn parse_timestamp(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<i64> { s.get(from..from + len)?.parse().ok() };
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (h, mi, sec) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + sec)
}

fn parse_stars(json: &str) -> Option<u64> {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()?
        .get("stargazers_count")?
        .as_u64()
}

fn collect_releases(value: &serde_json::Value, out: &mut Vec<Release>) {
    let Some(items) = value.as_array() else {
        return;
    };
    for item in items {
        if item.is_array() {
            // `gh api --paginate --slurp` wraps each page in an array.
            collect_releases(item, out);
            continue;
        }
        if item.get("draft").and_then(|d| d.as_bool()) == Some(true) {
            continue;
        }
        let (Some(tag), Some(published)) = (
            item.get("tag_name").and_then(|t| t.as_str()),
            item.get("published_at").and_then(|p| p.as_str()),
        ) else {
            continue;
        };
        if let Some(published_ts) = parse_timestamp(published) {
            out.push(Release {
                tag: tag.to_string(),
                published_ts,
            });
        }
    }
}

/// `Some(vec![])` means GitHub answered: no public release.
/// `None` means the answer could not be read at all.
fn parse_releases(json: &str) -> Option<Vec<Release>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    if !value.is_array() {
        return None;
    }
    let mut out = Vec::new();
    collect_releases(&value, &mut out);
    Some(out)
}

/// Authenticated route first: `gh` carries the user's login, so private
/// repos work and the unauthenticated rate limit does not apply.
fn gh_api(path: &str, paginate: bool) -> Option<String> {
    let mut cmd = Command::new("gh");
    cmd.arg("api");
    if paginate {
        cmd.args(["--paginate", "--slurp"]);
    }
    let out = cmd
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Unauthenticated fallback for machines without `gh` (public repos).
fn curl_api(path: &str) -> Option<String> {
    let base = std::env::var("DSA_GITHUB_API_BASE")
        .unwrap_or_else(|_| "https://api.github.com".to_string());
    let url = format!("{}/{}", base.trim_end_matches('/'), path);
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "3",
            "--max-time",
            "10",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: dsa",
            &url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn fetch_stars(slug: &str) -> Option<u64> {
    let path = format!("repos/{slug}");
    gh_api(&path, false)
        .and_then(|json| parse_stars(&json))
        .or_else(|| curl_api(&path).and_then(|json| parse_stars(&json)))
}

fn fetch_releases(slug: &str) -> Option<Vec<Release>> {
    if let Some(releases) = gh_api(&format!("repos/{slug}/releases?per_page=100"), true)
        .and_then(|json| parse_releases(&json))
    {
        return Some(releases);
    }
    // curl has no pagination helper: walk pages until a short one.
    // Any failed page makes the first release unknowable, so the whole
    // answer is unknown rather than silently truncated.
    let mut all = Vec::new();
    for page in 1..=100 {
        let json = curl_api(&format!("repos/{slug}/releases?per_page=100&page={page}"))?;
        let releases = parse_releases(&json)?;
        let short_page = releases.len() < 100;
        all.extend(releases);
        if short_page {
            return Some(all);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CiRun {
    workflow: String,
    branch: Option<String>,
    sha: String,
    state: String,
    ts: i64,
}

/// The newest workflow run on any branch. Tracking the run itself,
/// labelled with its own workflow/branch/hash, avoids claiming CI
/// for a header commit that may sit on a scratch branch with none.
#[derive(Clone, Debug, PartialEq, Eq)]
enum CiStatus {
    Unknown,
    None,
    Run(CiRun),
}

/// `None` means the answer could not be read; `Some(CiStatus::None)`
/// means GitHub answered: the repo has no workflow runs.
fn parse_latest_ci(json: &str) -> Option<CiStatus> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let runs = value.get("workflow_runs")?.as_array()?;
    let Some(run) = runs.first() else {
        return Some(CiStatus::None);
    };
    let status = run.get("status").and_then(|s| s.as_str()).unwrap_or("");
    let state = match status {
        "completed" => run
            .get("conclusion")
            .and_then(|c| c.as_str())
            .unwrap_or("completed")
            .replace('_', " "),
        "in_progress" => "running".to_string(),
        other if !other.is_empty() => other.replace('_', " "),
        _ => "unknown".to_string(),
    };
    // Age counts from when the run finished, or from when it
    // started while it is still going.
    let ts = ["updated_at", "run_started_at", "created_at"]
        .iter()
        .filter(|key| status == "completed" || **key != "updated_at")
        .find_map(|key| {
            run.get(key)
                .and_then(|t| t.as_str())
                .and_then(parse_timestamp)
        })
        .unwrap_or(0);
    Some(CiStatus::Run(CiRun {
        workflow: run
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("CI")
            .to_string(),
        branch: run
            .get("head_branch")
            .and_then(|b| b.as_str())
            .filter(|b| !b.is_empty())
            .map(|b| b.to_string()),
        sha: run
            .get("head_sha")
            .and_then(|s| s.as_str())
            .map(|s| s.chars().take(7).collect())
            .unwrap_or_default(),
        state,
        ts,
    }))
}

fn fetch_latest_ci(slug: &str) -> CiStatus {
    let path = format!("repos/{slug}/actions/runs?per_page=1");
    gh_api(&path, false)
        .and_then(|json| parse_latest_ci(&json))
        .or_else(|| curl_api(&path).and_then(|json| parse_latest_ci(&json)))
        .unwrap_or(CiStatus::Unknown)
}

fn compact_ts_age(ts: i64, now: i64) -> String {
    let secs = (now - ts).max(0);
    match secs {
        0..=59 => format!("{secs}s ago"),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86_399 => format!("{}h ago", secs / 3600),
        86_400..=604_799 => format!("{}d ago", secs / 86_400),
        604_800..=2_591_999 => format!("{}w ago", secs / 604_800),
        2_592_000..=31_535_999 => format!("{}mo ago", secs / 2_592_000),
        _ => format!("{}y ago", secs / 31_536_000),
    }
}

fn ci_line(ci: &CiStatus, now: i64, palette: &Palette) -> String {
    match ci {
        CiStatus::Unknown => format!("{} {}", palette.label("Latest CI:"), palette.gray("unknown")),
        CiStatus::None => format!("{} {}", palette.label("Latest CI:"), palette.gray("none")),
        CiStatus::Run(run) => {
            let state = match run.state.as_str() {
                "success" => palette.green(&run.state),
                "failure" | "timed out" | "startup failure" => palette.paint("91", &run.state),
                "running" | "queued" | "waiting" | "requested" | "pending" => {
                    palette.paint("93", &run.state)
                }
                _ => palette.gray(&run.state),
            };
            let mut line = format!(
                "{} {} {}",
                palette.label("Latest CI:"),
                state,
                palette.gray(&format!("\u{b7} {}", run.workflow))
            );
            match &run.branch {
                Some(branch) => {
                    line += &format!(
                        " {} {}",
                        palette.gray(&format!("\u{b7} {branch} @")),
                        palette.dark_green(&run.sha)
                    );
                }
                None => {
                    line += &format!(
                        " {} {}",
                        palette.gray("\u{b7} @"),
                        palette.dark_green(&run.sha)
                    );
                }
            }
            line += &format!(
                " {}",
                palette.gray(&format!("\u{b7} {}", compact_ts_age(run.ts, now)))
            );
            line
        }
    }
}

struct GithubStats {
    stars: Option<u64>,
    releases: Option<Vec<Release>>,
    ci: CiStatus,
}

/// Stars, releases and latest CI, fetched side by side; any of them
/// may be unknown (offline, rate-limited, no access) without
/// failing the command.
fn github_stats(slug: &str) -> GithubStats {
    std::thread::scope(|scope| {
        let stars = scope.spawn(|| fetch_stars(slug));
        let releases = scope.spawn(|| fetch_releases(slug));
        let ci = scope.spawn(|| fetch_latest_ci(slug));
        GithubStats {
            stars: stars.join().unwrap_or(None),
            releases: releases.join().unwrap_or(None),
            ci: ci.join().unwrap_or(CiStatus::Unknown),
        }
    })
}

fn release_age(published_ts: i64, now: i64) -> String {
    match ((now - published_ts) / 86_400).max(0) {
        0 => "today".to_string(),
        1 => "1 day ago".to_string(),
        days => format!("{days} days ago"),
    }
}

fn release_lines(releases: Option<&[Release]>, now: i64, palette: &Palette) -> Vec<String> {
    let Some(releases) = releases else {
        return vec![format!(
            "{} {}",
            palette.label("Releases:"),
            palette.gray("unknown")
        )];
    };
    if releases.is_empty() {
        return vec![palette.label("No Release yet")];
    }
    // The API lists newest first: on a same-timestamp tie the first
    // entry is the latest, the last entry is the first.
    let mut latest = &releases[0];
    let mut first = &releases[0];
    for release in releases {
        if release.published_ts > latest.published_ts {
            latest = release;
        }
        if release.published_ts <= first.published_ts {
            first = release;
        }
    }
    let mut lines = vec![format!(
        "{} {}{}",
        palette.label("Latest Release:"),
        latest.tag,
        palette.gray(&format!("({})", release_age(latest.published_ts, now)))
    )];
    if releases.len() > 1 {
        lines.push(format!(
            "{} {}{}",
            palette.label("First Release:"),
            first.tag,
            palette.gray(&format!("({})", release_age(first.published_ts, now)))
        ));
    }
    lines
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
    // Stars/releases need the network; fetch while the git history
    // below is being read, and join when the output is built.
    let stats = slug
        .clone()
        .map(|s| std::thread::spawn(move || github_stats(&s)));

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
    let palette = Palette::for_stdout();
    let mut out = String::new();
    let title = match &slug {
        Some(s) => s.clone(),
        None => name.clone(),
    };
    let _ = writeln!(
        out,
        "{}",
        palette.bar(&format!("{title} \u{b7} {branch} @ {hash} \u{b7} {age}"))
    );
    if branch != "main" {
        if let Some(m) = &main_hash {
            let _ = writeln!(
                out,
                "{} {} {}",
                palette.yellow("main"),
                palette.gray("@"),
                palette.gray(m)
            );
        }
    }
    let _ = writeln!(
        out,
        "{} {} {}",
        palette.label("REPO AGE"),
        palette.pink(&format!("{age_days}days")),
        palette.gray(&format!("(since {})", pretty(first)))
    );
    let stats = stats
        .and_then(|handle| handle.join().ok())
        .unwrap_or(GithubStats {
            stars: None,
            releases: None,
            ci: CiStatus::Unknown,
        });
    if slug.is_some() {
        let stars = match stats.stars {
            Some(n) => thousands(n),
            None => "?".to_string(),
        };
        let _ = writeln!(
            out,
            "{} {}",
            palette.label("Stars:"),
            palette.pink(&stars)
        );
    }
    let _ = writeln!(
        out,
        "{} {} {}",
        palette.label("TOTAL COMMITS"),
        palette.gray("(ALL BRANCHES)"),
        palette.pink(&thousands(total))
    );
    let _ = writeln!(
        out,
        "{} {} {}",
        palette.label("MOST COMMITS IN A DAY"),
        palette.pink(&busy_count.to_string()),
        palette.gray(&format!("({})", pretty(busy_day)))
    );
    if slug.is_some() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        for line in release_lines(stats.releases.as_deref(), now, &palette) {
            let _ = writeln!(out, "{line}");
        }
        let _ = writeln!(out, "{}", ci_line(&stats.ci, now, &palette));
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "{}",
        palette.bar(&format!("10 most recent commits \u{2014} {branch}"))
    );
    let log = git(&top, &[
        "log", "-10", "--format=%h%x09%s%x09%cr", &branch_ref,
    ]).unwrap_or_default();
    for line in log.lines() {
        let mut f = line.split('\t');
        if let (Some(h), Some(subject), Some(rel)) = (f.next(), f.next(), f.next()) {
            let _ = writeln!(
                out,
                "{} {} {}",
                palette.dark_green(h),
                palette.green(subject),
                palette.white(&compact_age(rel))
            );
        }
    }
    let _ = writeln!(out);
    out.push_str(&branch_tree(&top, &palette));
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
    ts: i64,
}


fn branch_tree(dir: &Path, palette: &Palette) -> String {

    let default = git(dir, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .map(|s| s.trim().trim_start_matches("origin/").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "main".to_string());
    let current = git(dir, &["branch", "--show-current"]).unwrap_or_default();
    let current = current.trim().to_string();

    let Some(refs) = git(dir, &[
        "for-each-ref", "--format=%(refname:short)%09%(objectname:short)%09%(committerdate:relative)%09%(committerdate:unix)%09%(subject)",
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
        let mut parts = line.splitn(5, '\t');
        let (Some(raw), Some(hash), Some(age), Some(ts), Some(subject)) = (parts.next(), parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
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
            ts: ts.parse().unwrap_or(0),
        });
    }

    // Tree: default branch is the trunk line; others group by prefix.
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} {}",
        palette.label("branches"),
        palette.gray(&format!("(default: {default})"))
    );
    let mut groups: BTreeMap<String, Vec<&Branch>> = BTreeMap::new();
    for b in seen.values() {
        if b.name == default {
            continue;
        }
        let group = b.name.split('/').next().unwrap_or("").to_string();
        groups.entry(group).or_default().push(b);
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let render = |b: &Branch| -> String {
        let star = if b.current {
            palette.yellow("* ")
        } else {
            String::new()
        };
        let name = if b.name == default {
            palette.yellow(&b.name)
        } else {
            palette.green(&b.name)
        };
        let mut note = String::new();
        if b.ahead > 0 {
            note += &format!(" {}", palette.green(&format!("↑{}", b.ahead)));
        }
        if b.behind > 0 {
            note += &format!(" {}", palette.dark_gray(&format!("↓{}", b.behind)));
        }
        if b.merged && b.name != default {
            note += &format!(" {}", palette.gray("merged"));
        }
        format!(
            "{star}{name}  {}{note} {}",
            palette.gray(&b.hash),
            palette.paint(branch_age_code(b.ts, now), &b.age)
        )
    };
    let subject = |b: &Branch| palette.dark_green(&b.subject);
    if let Some(b) = seen.get(&default) {
        let _ = writeln!(out, "{} {}", palette.dark_gray("├──"), render(b));
        let _ = writeln!(out, "{} {}", palette.dark_gray("│  "), subject(b));
    }
    let group_count = groups.len();
    for (i, (group, branches)) in groups.iter().enumerate() {
        let last_group = i + 1 == group_count;
        let elbow = if last_group { "╰──" } else { "├──" };
        let stem = if last_group { "    " } else { "│   " };
        if branches.len() == 1 && !branches[0].name.contains('/') {
            let _ = writeln!(
                out,
                "{} {}",
                palette.dark_gray(elbow),
                render(branches[0])
            );
            let _ = writeln!(
                out,
                "{}    {}",
                palette.dark_gray(if last_group { " " } else { "│" }),
                subject(branches[0])
            );
            continue;
        }
        let _ = writeln!(
            out,
            "{} {}",
            palette.dark_gray(elbow),
            palette.label(&format!("{group}/"))
        );
        for (j, b) in branches.iter().enumerate() {
            let e = if j + 1 == branches.len() { "╰──" } else { "├──" };
            let _ = writeln!(
                out,
                "{}{} {}",
                palette.dark_gray(stem),
                palette.dark_gray(e),
                render(b)
            );
            let _ = writeln!(
                out,
                "{}{} {}",
                palette.dark_gray(stem),
                palette.dark_gray(if j + 1 == branches.len() { "    " } else { "│   " }),
                subject(b)
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2027-01-01T00:00:00Z
    const NOW: i64 = 1_798_761_600;

    fn release(tag: &str, published: &str) -> Release {
        Release {
            tag: tag.to_string(),
            published_ts: parse_timestamp(published).unwrap(),
        }
    }

    #[test]
    fn timestamps_parse_to_epoch_seconds() {
        assert_eq!(parse_timestamp("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_timestamp("2027-01-01T00:00:00Z"), Some(NOW));
        assert_eq!(parse_timestamp("2026-12-22T00:00:00Z"), Some(NOW - 10 * 86_400));
        assert_eq!(parse_timestamp("not a date"), None);
        assert_eq!(parse_timestamp("2026-13-01T00:00:00Z"), None);
    }

    #[test]
    fn stars_parse_from_repo_json() {
        assert_eq!(parse_stars(r#"{"stargazers_count":0}"#), Some(0));
        assert_eq!(parse_stars(r#"{"stargazers_count":12345}"#), Some(12345));
        assert_eq!(parse_stars(r#"{"message":"Not Found"}"#), None);
        assert_eq!(parse_stars("not json"), None);
    }

    #[test]
    fn releases_parse_and_skip_drafts() {
        let json = r#"[
            {"tag_name":"v2.0.0","draft":false,"published_at":"2026-12-22T00:00:00Z"},
            {"tag_name":"v3.0.0-rc1","draft":true,"published_at":null},
            {"tag_name":"v1.0.0","draft":false,"published_at":"2026-06-14T00:00:00Z"}
        ]"#;
        let releases = parse_releases(json).unwrap();
        assert_eq!(releases.len(), 2);
        assert_eq!(releases[0].tag, "v2.0.0");
        assert_eq!(releases[1].tag, "v1.0.0");
    }

    #[test]
    fn releases_parse_slurped_pages_and_empty() {
        let slurped = r#"[[{"tag_name":"v1","published_at":"2026-12-22T00:00:00Z"}],[]]"#;
        assert_eq!(parse_releases(slurped).unwrap().len(), 1);
        assert_eq!(parse_releases("[]"), Some(vec![]));
        assert_eq!(parse_releases(r#"{"message":"Not Found"}"#), None);
    }

    #[test]
    fn release_lines_cover_none_unknown_one_and_many() {
        assert_eq!(release_lines(None, NOW, &Palette::plain()), ["Releases: unknown"]);
        assert_eq!(release_lines(Some(&[]), NOW, &Palette::plain()), ["No Release yet"]);

        let one = [release("2026.12.22", "2026-12-22T00:00:00Z")];
        assert_eq!(
            release_lines(Some(&one), NOW, &Palette::plain()),
            ["Latest Release: 2026.12.22(10 days ago)"]
        );

        // Newest first, as the API returns them.
        let many = [
            release("2026.12.22", "2026-12-22T00:00:00Z"),
            release("2026.12.31", "2026-12-31T00:00:00Z"),
            release("2016.06.14", "2016-06-14T00:00:00Z"),
        ];
        assert_eq!(
            release_lines(Some(&many), NOW, &Palette::plain()),
            [
                "Latest Release: 2026.12.31(1 day ago)",
                "First Release: 2016.06.14(3853 days ago)",
            ]
        );
    }

    #[test]
    fn latest_ci_parses_run_states() {
        let failure = r#"{"total_count":9,"workflow_runs":[{
            "name":"test","head_branch":"feat/daemon-jobs",
            "head_sha":"0ddaf597702a89f2833fb8195ddb616c9ee77293",
            "status":"completed","conclusion":"failure",
            "created_at":"2026-12-31T23:00:00Z",
            "updated_at":"2026-12-31T23:30:00Z"}]}"#;
        assert_eq!(
            ci_line(&parse_latest_ci(failure).unwrap(), NOW, &Palette::plain()),
            "Latest CI: failure \u{b7} test \u{b7} feat/daemon-jobs @ 0ddaf59 \u{b7} 30m ago"
        );

        let running = r#"{"workflow_runs":[{
            "name":"ci","head_branch":"main","head_sha":"e2d63a1aaaa",
            "status":"in_progress","conclusion":null,
            "created_at":"2026-12-31T23:50:00Z",
            "run_started_at":"2026-12-31T23:52:00Z",
            "updated_at":"2026-12-31T23:59:00Z"}]}"#;
        assert_eq!(
            ci_line(&parse_latest_ci(running).unwrap(), NOW, &Palette::plain()),
            "Latest CI: running \u{b7} ci \u{b7} main @ e2d63a1 \u{b7} 8m ago"
        );

        let cancelled = r#"{"workflow_runs":[{
            "name":"ci","head_branch":null,"head_sha":"abc1234aaaa",
            "status":"completed","conclusion":"cancelled",
            "updated_at":"2026-12-30T00:00:00Z"}]}"#;
        assert_eq!(
            ci_line(&parse_latest_ci(cancelled).unwrap(), NOW, &Palette::plain()),
            "Latest CI: cancelled \u{b7} ci \u{b7} @ abc1234 \u{b7} 2d ago"
        );
    }

    #[test]
    fn latest_ci_none_and_unknown_are_distinct() {
        assert_eq!(
            parse_latest_ci(r#"{"total_count":0,"workflow_runs":[]}"#),
            Some(CiStatus::None)
        );
        assert_eq!(ci_line(&CiStatus::None, NOW, &Palette::plain()), "Latest CI: none");
        assert_eq!(parse_latest_ci(r#"{"message":"Not Found"}"#), None);
        assert_eq!(ci_line(&CiStatus::Unknown, NOW, &Palette::plain()), "Latest CI: unknown");
    }

    #[test]
    fn compact_ts_age_units() {
        assert_eq!(compact_ts_age(NOW - 45, NOW), "45s ago");
        assert_eq!(compact_ts_age(NOW - 12 * 60, NOW), "12m ago");
        assert_eq!(compact_ts_age(NOW - 17 * 3600, NOW), "17h ago");
        assert_eq!(compact_ts_age(NOW - 3 * 86_400, NOW), "3d ago");
        assert_eq!(compact_ts_age(NOW - 21 * 86_400, NOW), "3w ago");
        assert_eq!(compact_ts_age(NOW - 90 * 86_400, NOW), "3mo ago");
        assert_eq!(compact_ts_age(NOW - 800 * 86_400, NOW), "2y ago");
    }

    #[test]
    fn palette_paints_and_plain_is_untouched() {
        let plain = Palette::plain();
        assert_eq!(plain.bar("header"), "header");
        assert_eq!(plain.label("REPO AGE"), "REPO AGE");
        assert_eq!(plain.pink("63"), "63");

        let color = Palette {
            enabled: true,
            width: 10,
        };
        // White bold on green, padded to the bar width.
        assert_eq!(color.bar("hi"), "\x1b[1;97;48;5;22mhi        \x1b[0m");
        assert_eq!(color.label("REPO AGE"), "\x1b[1;32mREPO AGE\x1b[0m");
        assert_eq!(color.pink("63"), "\x1b[38;5;213m63\x1b[0m");
        assert_eq!(color.gray("(since)"), "\x1b[90m(since)\x1b[0m");
        assert_eq!(color.dark_green("abc1234"), "\x1b[38;5;28mabc1234\x1b[0m");
        assert_eq!(color.green("subject"), "\x1b[92msubject\x1b[0m");
        assert_eq!(color.white("3m ago"), "\x1b[97m3m ago\x1b[0m");
        assert_eq!(color.yellow("main"), "\x1b[1;33mmain\x1b[0m");
        assert_eq!(color.dark_gray("↓3"), "\x1b[38;5;240m↓3\x1b[0m");
        // A bar longer than the width is never truncated.
        assert_eq!(
            color.bar("a very long header line"),
            "\x1b[1;97;48;5;22ma very long header line\x1b[0m"
        );
    }

    #[test]
    fn branch_age_colour_boundary_is_three_days() {
        assert_eq!(branch_age_code(NOW, NOW), "92");
        assert_eq!(branch_age_code(NOW - 3 * 86_400, NOW), "92");
        assert_eq!(branch_age_code(NOW - 3 * 86_400 - 1, NOW), "38;5;240");
        assert_eq!(branch_age_code(NOW - 30 * 86_400, NOW), "38;5;240");
    }

    #[test]
    fn release_age_wording() {
        assert_eq!(release_age(NOW, NOW), "today");
        assert_eq!(release_age(NOW - 86_400, NOW), "1 day ago");
        assert_eq!(release_age(NOW - 200 * 86_400, NOW), "200 days ago");
        assert_eq!(release_age(NOW + 3600, NOW), "today");
    }
}
