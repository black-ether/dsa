mod colors;
mod glob;
mod metrics;
mod util;

use std::cmp::Ordering;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use colors::Colors;
use glob::GlobMatcher;
use regex::{Regex, RegexBuilder};
use util::{ascii_lower, bash_quote, display_name, env_path, fold_cmp, join_posix, json_string, posix_display};

const HELP: &str = r#"Usage
  dsa [OPTIONS] [PATH]
  dsa [OPTIONS] -- PATH

List a directory as a tree. PATH defaults to the current directory.

Listing options
  -a, --all      Include dot-prefixed entries.
  -d, --dirs-only
                 List directories only.
  -l, --depth LEVEL
                 Descend LEVEL levels below the immediate entries.
                 The default, 0, lists only immediate entries.
  -i, --index    Number entries in display order. In the same shell, use
                 asd INDEX to open an entry, pp add -i INDEX to bookmark
                 it, or $aINDEX as its path in any command: rm "$a3".
  -j, --json     Output a JSON array instead of a tree. Combine with -i
                 to include an Index field and share the numbered paths.
  -f, --folder-counts
                 Show immediate folder counts as [files/directories | F/D].
  -s, --sizes    Show file sizes and recursive folder sizes.
  --lines        Show file newline counts as L<number>, like wc -l.
  -sp, --sort KEYS
                 Apply comma-separated sort keys at each level. Name
                 ascending is the default and breaks ties.

  n, name / nd   Name ascending / descending
  df / ff        Directories first / files first
  s / sd         Size ascending / descending
  dm / dmd       Modified time oldest / newest first
  dc / dcd       Creation time oldest / newest first, where available
  la / lad       Access time oldest / newest first
  fp / fpd       Full path ascending / descending
  t / td         Extension ascending / descending

Exclusions
  -xf, --exclude-file REGEX
                 Exclude files by name.
  -xd, --exclude-dir GLOB
                 Exclude directories by name using a shell glob.
  -xdr, --exclude-dir-regex REGEX
                 Exclude directories by name using a regex.

  Quote patterns and repeat flags to supply multiple patterns. Matching
  is case-insensitive and applies at every depth. Regexes use Rust regex
  syntax. Excluded directories are skipped during traversal.
  Folder counts and sizes measure folder contents before exclusions.

Other options
  -c, --compact  Clean concise whole-repo tree (not implemented yet).
  -af, --auto-filter
                 Auto filter for compact mode (not implemented yet).
  -is, --isolate PATTERN
                 Isolate matching entries (not implemented yet).
  -mf, --match-file NAME [SECONDS [DEPTH]]
                 Exact-name file search (not implemented yet).
  -mfd, --match-folder NAME [SECONDS [DEPTH]]
                 Exact-name folder search (not implemented yet).
  --out FILE     Write the view to a file (not implemented yet).
  -h, --help     Show this help.
  --update       Update and reload dsa from the latest release.
  --             Treat subsequent arguments as literal paths.

Set NO_COLOR=1 for plain terminal output. JSON and redirected output
are plain automatically. File and folder colors come from
~/.config/powerpath-bash/colors.conf (file=green, folder=bold green).
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortKey {
    NameAsc,
    NameDesc,
    FullPathAsc,
    FullPathDesc,
    DirsFirst,
    FilesFirst,
    SizeAsc,
    SizeDesc,
    ModifiedAsc,
    ModifiedDesc,
    CreatedAsc,
    CreatedDesc,
    AccessedAsc,
    AccessedDesc,
    ExtensionAsc,
    ExtensionDesc,
}

struct Options {
    show_hidden: bool,
    directories_only: bool,
    depth: u32,
    show_index: bool,
    show_json: bool,
    show_counts: bool,
    show_size: bool,
    show_lines: bool,
    sort_keys: Vec<SortKey>,
    sort_size: bool,
    excluded_file_regexes: Vec<Regex>,
    excluded_dir_globs: Vec<GlobMatcher>,
    excluded_dir_regexes: Vec<Regex>,
    target: String,
}

struct Entry {
    name: String,
    rel: String,
    path: PathBuf,
    is_dir: bool,
    is_file: bool,
    is_symlink: bool,
}

#[derive(Clone, Copy, Default)]
struct TimeVals {
    modified: Option<SystemTime>,
    accessed: Option<SystemTime>,
    created: Option<SystemTime>,
}

struct Level {
    entries: Vec<Entry>,
    measurements: Vec<Option<(u64, u64)>>,
    order: Vec<usize>,
}

struct Renderer<'a> {
    opts: &'a Options,
    colors: &'a Colors,
    base: String,
    index_count: u64,
}

fn main() {
    let code = run();
    std::process::exit(code);
}

fn run() -> i32 {
    let args: Vec<std::ffi::OsString> = env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--update" {
        eprintln!("dsa: run install.sh and reload Bash to enable updates");
        return 1;
    }
    let opts = match parse_args(&args) {
        Ok(o) => o,
        Err(code) => return code,
    };

    let target_raw = opts.target.clone();
    if target_raw.is_empty() {
        eprintln!("dsa: cannot list directory {}", bash_quote(&target_raw));
        return 1;
    }
    let fs_target = if target_raw.starts_with('-') {
        format!("./{}", target_raw)
    } else {
        target_raw.clone()
    };
    let target_path = env_path(OsStr::new(&fs_target));
    let canonical = match fs::canonicalize(&target_path) {
        Ok(p) => p,
        Err(_) => {
            eprintln!("dsa: cannot list directory {}", bash_quote(&target_raw));
            return 1;
        }
    };
    match fs::metadata(&canonical) {
        Ok(m) if m.is_dir() => {}
        _ => {
            eprintln!("dsa: cannot list directory {}", bash_quote(&target_raw));
            return 1;
        }
    }
    if fs::read_dir(&canonical).is_err() {
        eprintln!("dsa: cannot list directory {}", bash_quote(&target_raw));
        return 1;
    }

    let base = posix_display(&canonical);
    let colors = Colors::for_stdout(opts.show_json);
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let mut renderer = Renderer {
        opts: &opts,
        colors: &colors,
        base,
        index_count: 0,
    };

    let result: io::Result<()> = (|| {
        if opts.show_json {
            out.write_all(b"[")?;
            renderer.render_json_tree(&canonical, "", opts.depth, &mut out)?;
            out.write_all(b"]\n")?;
        } else {
            let root = renderer.root_name(&canonical);
            write!(
                out,
                "\n{}{}{}{}/{}\n",
                colors.folder,
                display_name(&root),
                colors.reset,
                colors.gray,
                colors.reset
            )?;
            renderer.render_text_tree(&canonical, "", "", opts.depth, &mut out)?;
            if opts.depth == 0 {
                out.write_all(b"\n")?;
            }
        }
        out.flush()
    })();
    if result.is_err() {
        return 1;
    }
    0
}

fn parse_args(args: &[std::ffi::OsString]) -> Result<Options, i32> {
    let mut opts = Options {
        show_hidden: false,
        directories_only: false,
        depth: 0,
        show_index: false,
        show_json: false,
        show_counts: false,
        show_size: false,
        show_lines: false,
        sort_keys: Vec::new(),
        sort_size: false,
        excluded_file_regexes: Vec::new(),
        excluded_dir_globs: Vec::new(),
        excluded_dir_regexes: Vec::new(),
        target: ".".to_string(),
    };
    let mut have_target = false;
    let mut literal = false;
    let mut i = 0usize;
    while i < args.len() {
        let current = args[i].to_string_lossy().into_owned();
        if !literal {
            match current.as_str() {
                "-h" | "--help" => {
                    print!("{}", HELP);
                    return Err(0);
                }
                "-a" | "--all" => {
                    opts.show_hidden = true;
                    i += 1;
                    continue;
                }
                "-d" | "--dirs-only" => {
                    opts.directories_only = true;
                    i += 1;
                    continue;
                }
                "-i" | "--index" => {
                    opts.show_index = true;
                    i += 1;
                    continue;
                }
                "-j" | "--json" => {
                    opts.show_json = true;
                    i += 1;
                    continue;
                }
                "-f" | "--folder-counts" => {
                    opts.show_counts = true;
                    i += 1;
                    continue;
                }
                "-s" | "--sizes" => {
                    opts.show_size = true;
                    i += 1;
                    continue;
                }
                "--lines" => {
                    opts.show_lines = true;
                    i += 1;
                    continue;
                }
                "-c" | "--compact" => {
                    eprintln!("dsa: compact mode (-c) is not implemented yet");
                    return Err(2);
                }
                "-af" | "--auto-filter" => {
                    eprintln!("dsa: auto filter (-af) is not implemented yet");
                    return Err(2);
                }
                "-is" | "--isolate" => {
                    eprintln!("dsa: isolate (-is) is not implemented yet");
                    return Err(2);
                }
                "-mf" | "--match-file" => {
                    eprintln!("dsa: match-file (-mf) is not implemented yet");
                    return Err(2);
                }
                "-mfd" | "--match-folder" => {
                    eprintln!("dsa: match-folder (-mfd) is not implemented yet");
                    return Err(2);
                }
                "--out" => {
                    eprintln!("dsa: agent mode (--out) is not implemented yet");
                    return Err(2);
                }
                "--" => {
                    literal = true;
                    i += 1;
                    continue;
                }
                "-l" | "--depth" => {
                    let val = if i + 1 < args.len() {
                        args[i + 1].to_string_lossy().into_owned()
                    } else {
                        String::new()
                    };
                    if val.is_empty() || !val.bytes().all(|b| b.is_ascii_digit()) {
                        eprintln!("dsa: -l expects a nonnegative integer");
                        return Err(2);
                    }
                    let trimmed = val.trim_start_matches('0');
                    let digits = if trimmed.is_empty() { "0" } else { trimmed };
                    if digits.len() > 10 {
                        eprintln!("dsa: -l maximum is 2147483647");
                        return Err(2);
                    }
                    let parsed: u64 = digits.parse().unwrap_or(u64::MAX);
                    if parsed > 2147483647 {
                        eprintln!("dsa: -l maximum is 2147483647");
                        return Err(2);
                    }
                    opts.depth = parsed as u32;
                    i += 2;
                    continue;
                }
                "-sp" | "--sort" => {
                    let val = if i + 1 < args.len() {
                        args[i + 1].to_string_lossy().into_owned()
                    } else {
                        String::new()
                    };
                    if val.is_empty() || val.ends_with(',') || val.contains('\n') {
                        eprintln!("dsa: -sp expects comma-separated sort keys");
                        return Err(2);
                    }
                    for raw in val.split(',') {
                        let part = raw.trim_matches(|c| c == ' ' || c == '\t');
                        let key = ascii_lower(part);
                        let parsed = match key.as_str() {
                            "n" | "name" => SortKey::NameAsc,
                            "nd" => SortKey::NameDesc,
                            "df" => SortKey::DirsFirst,
                            "ff" => SortKey::FilesFirst,
                            "s" => {
                                opts.sort_size = true;
                                SortKey::SizeAsc
                            }
                            "sd" => {
                                opts.sort_size = true;
                                SortKey::SizeDesc
                            }
                            "dm" => SortKey::ModifiedAsc,
                            "dmd" => SortKey::ModifiedDesc,
                            "dc" => SortKey::CreatedAsc,
                            "dcd" => SortKey::CreatedDesc,
                            "la" => SortKey::AccessedAsc,
                            "lad" => SortKey::AccessedDesc,
                            "fp" => SortKey::FullPathAsc,
                            "fpd" => SortKey::FullPathDesc,
                            "t" => SortKey::ExtensionAsc,
                            "td" => SortKey::ExtensionDesc,
                            _ => {
                                eprintln!("dsa: unknown sort key {}", bash_quote(&key));
                                return Err(2);
                            }
                        };
                        opts.sort_keys.push(parsed);
                    }
                    i += 2;
                    continue;
                }
                "-xf" | "--exclude-file" | "-xd" | "--exclude-dir" | "-xdr"
                | "--exclude-dir-regex" => {
                    let canonical_flag = match current.as_str() {
                        "--exclude-file" => "-xf",
                        "--exclude-dir" => "-xd",
                        "--exclude-dir-regex" => "-xdr",
                        other => other,
                    };
                    let pattern = if i + 1 < args.len() {
                        args[i + 1].to_string_lossy().into_owned()
                    } else {
                        String::new()
                    };
                    if pattern.is_empty() {
                        eprintln!("dsa: {} expects an exclusion pattern", canonical_flag);
                        return Err(2);
                    }
                    if canonical_flag == "-xd" {
                        opts.excluded_dir_globs.push(GlobMatcher::new(&pattern));
                    } else {
                        match RegexBuilder::new(&pattern)
                            .case_insensitive(true)
                            .build()
                        {
                            Ok(re) => {
                                if canonical_flag == "-xf" {
                                    opts.excluded_file_regexes.push(re);
                                } else {
                                    opts.excluded_dir_regexes.push(re);
                                }
                            }
                            Err(_) => {
                                eprintln!(
                                    "dsa: invalid regular expression for {}: {}",
                                    canonical_flag,
                                    bash_quote(&pattern)
                                );
                                return Err(2);
                            }
                        }
                    }
                    i += 2;
                    continue;
                }
                _ => {
                    if current.starts_with('-') {
                        eprintln!(
                            "dsa: unknown option {}. See dsa --help.",
                            bash_quote(&current)
                        );
                        return Err(2);
                    }
                }
            }
        }
        if have_target {
            eprintln!("dsa: expected one directory path");
            return Err(2);
        }
        opts.target = current;
        have_target = true;
        i += 1;
    }
    Ok(opts)
}

impl<'a> Renderer<'a> {
    fn root_name(&self, canonical: &Path) -> String {
        let s = posix_display(canonical);
        let trimmed = s.trim_end_matches('/');
        trimmed.rsplit('/').next().unwrap_or("").to_string()
    }

    fn render_text_tree(
        &mut self,
        dir: &Path,
        rel_prefix: &str,
        indent: &str,
        depth: u32,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let level = build_level(self.opts, dir, rel_prefix);
        let total = level.entries.len();
        for (row, &idx) in level.order.iter().enumerate() {
            let entry = &level.entries[idx];
            let measurement = level.measurements[idx];
            let is_last = row + 1 == total;
            let prefix = if is_last { "╰── " } else { "├── " };
            let continuation = if is_last { "    " } else { "│   " };
            let label = if self.opts.show_index {
                self.index_count += 1;
                format!("[{}] ", self.index_count)
            } else {
                String::new()
            };
            let entry_color = if entry.is_dir {
                &self.colors.folder
            } else {
                &self.colors.file
            };
            let shown_name = display_name(&entry.name);
            let mut suffix = String::new();
            if entry.is_dir && depth > 0 {
                suffix.push('/');
            }
            let mut metrics_label = String::new();
            if self.opts.show_counts && entry.is_dir {
                let (file_count, dir_count) = count_children(self.opts, &entry.path);
                metrics_label.push_str(&format!(" [{}/{} | F/D]", file_count, dir_count));
            }
            if self.opts.show_size {
                let bytes = measurement.map(|(b, _)| b);
                metrics_label.push(' ');
                metrics_label.push_str(&metrics::format_size(bytes));
            }
            if self.opts.show_lines && !entry.is_dir {
                match measurement.map(|(_, l)| l) {
                    Some(n) => metrics_label.push_str(&format!(" L{}", n)),
                    None => metrics_label.push_str(" L?"),
                }
            }
            write!(
                out,
                "{}{}{}{}{}{}",
                indent,
                prefix,
                label,
                entry_color,
                shown_name,
                self.colors.reset
            )?;
            if !suffix.is_empty() || !metrics_label.is_empty() {
                write!(
                    out,
                    "{}{}{}{}",
                    self.colors.gray,
                    suffix,
                    metrics_label,
                    self.colors.reset
                )?;
            }
            write!(out, "\n")?;
            let descend = entry.is_dir && depth > 0 && !entry.is_symlink;
            if descend {
                let child_indent = format!("{}{}", indent, continuation);
                self.render_text_tree(
                    &entry.path,
                    &entry.rel,
                    &child_indent,
                    depth - 1,
                    out,
                )?;
            }
        }
        Ok(())
    }

    fn render_json_tree(
        &mut self,
        dir: &Path,
        rel_prefix: &str,
        depth: u32,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let level = build_level(self.opts, dir, rel_prefix);
        for (row, &idx) in level.order.iter().enumerate() {
            let entry = &level.entries[idx];
            let measurement = level.measurements[idx];
            if row > 0 {
                out.write_all(b",")?;
            }
            let full_name = join_posix(&self.base, &entry.rel);
            write!(
                out,
                "{{\"Name\":{},\"FullName\":{},\"IsDirectory\":{}",
                json_string(&entry.name),
                json_string(&full_name),
                if entry.is_dir { "true" } else { "false" }
            )?;
            if self.opts.show_index {
                self.index_count += 1;
                write!(out, ",\"Index\":{}", self.index_count)?;
            }
            if self.opts.show_counts && entry.is_dir {
                let (file_count, dir_count) = count_children(self.opts, &entry.path);
                write!(
                    out,
                    ",\"FileCount\":{},\"DirectoryCount\":{}",
                    file_count, dir_count
                )?;
            }
            if !entry.is_dir {
                let length = if self.opts.show_size {
                    measurement.map(|(b, _)| b)
                } else if entry.is_symlink {
                    fs::read_link(&entry.path)
                        .ok()
                        .map(|t| t.to_string_lossy().as_bytes().len() as u64)
                } else {
                    fs::symlink_metadata(&entry.path).ok().map(|m| m.len())
                };
                match length {
                    Some(n) => write!(out, ",\"Length\":{}", n)?,
                    None => out.write_all(b",\"Length\":null")?,
                }
            } else if self.opts.show_size {
                match measurement.map(|(b, _)| b) {
                    Some(n) => write!(out, ",\"Length\":{}", n)?,
                    None => out.write_all(b",\"Length\":null")?,
                }
            }
            if self.opts.show_lines && !entry.is_dir {
                match measurement.map(|(_, l)| l) {
                    Some(n) => write!(out, ",\"Lines\":{}", n)?,
                    None => out.write_all(b",\"Lines\":null")?,
                }
            }
            let descend = entry.is_dir && depth > 0 && !entry.is_symlink;
            if descend {
                out.write_all(b",\"Children\":[")?;
                self.render_json_tree(&entry.path, &entry.rel, depth - 1, out)?;
                out.write_all(b"]")?;
            }
            out.write_all(b"}")?;
        }
        Ok(())
    }
}

fn build_level(opts: &Options, dir: &Path, rel_prefix: &str) -> Level {
    let mut entries = collect_entries(opts, dir, rel_prefix);
    if entries.len() > 1 {
        entries.sort_by(|a, b| fold_cmp(&a.name, &b.name));
    }
    let n = entries.len();
    let mut measurements: Vec<Option<(u64, u64)>> = vec![None; n];
    if opts.show_size || opts.show_lines || opts.sort_size {
        let want_bytes = opts.show_size || opts.sort_size;
        let want_lines = opts.show_lines;
        for (idx, entry) in entries.iter().enumerate() {
            measurements[idx] = metrics::measure(&entry.path, want_bytes, want_lines);
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    if !opts.sort_keys.is_empty() && n > 1 {
        let need_times = opts.sort_keys.iter().any(|k| {
            matches!(
                k,
                SortKey::ModifiedAsc
                    | SortKey::ModifiedDesc
                    | SortKey::CreatedAsc
                    | SortKey::CreatedDesc
                    | SortKey::AccessedAsc
                    | SortKey::AccessedDesc
            )
        });
        let times: Vec<TimeVals> = if need_times {
            entries.iter().map(|e| read_times(&e.path)).collect()
        } else {
            vec![TimeVals::default(); n]
        };
        let need_ext = opts
            .sort_keys
            .iter()
            .any(|k| matches!(k, SortKey::ExtensionAsc | SortKey::ExtensionDesc));
        let exts: Vec<String> = if need_ext {
            entries.iter().map(entry_extension).collect()
        } else {
            vec![String::new(); n]
        };
        order.sort_by(|&a, &b| {
            for key in &opts.sort_keys {
                let ord = match key {
                    SortKey::NameAsc | SortKey::FullPathAsc => a.cmp(&b),
                    SortKey::NameDesc | SortKey::FullPathDesc => b.cmp(&a),
                    SortKey::DirsFirst => match (entries[a].is_dir, entries[b].is_dir) {
                        (true, false) => Ordering::Less,
                        (false, true) => Ordering::Greater,
                        _ => Ordering::Equal,
                    },
                    SortKey::FilesFirst => match (entries[a].is_dir, entries[b].is_dir) {
                        (false, true) => Ordering::Less,
                        (true, false) => Ordering::Greater,
                        _ => Ordering::Equal,
                    },
                    SortKey::SizeAsc => {
                        let va = measurements[a].map(|(bytes, _)| bytes);
                        let vb = measurements[b].map(|(bytes, _)| bytes);
                        va.cmp(&vb)
                    }
                    SortKey::SizeDesc => {
                        let va = measurements[a].map(|(bytes, _)| bytes);
                        let vb = measurements[b].map(|(bytes, _)| bytes);
                        vb.cmp(&va)
                    }
                    SortKey::ModifiedAsc => times[a].modified.cmp(&times[b].modified),
                    SortKey::ModifiedDesc => times[b].modified.cmp(&times[a].modified),
                    SortKey::CreatedAsc => times[a].created.cmp(&times[b].created),
                    SortKey::CreatedDesc => times[b].created.cmp(&times[a].created),
                    SortKey::AccessedAsc => times[a].accessed.cmp(&times[b].accessed),
                    SortKey::AccessedDesc => times[b].accessed.cmp(&times[a].accessed),
                    SortKey::ExtensionAsc => exts[a].as_bytes().cmp(exts[b].as_bytes()),
                    SortKey::ExtensionDesc => exts[b].as_bytes().cmp(exts[a].as_bytes()),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            Ordering::Equal
        });
    }
    Level {
        entries,
        measurements,
        order,
    }
}

fn collect_entries(opts: &Options, dir: &Path, rel_prefix: &str) -> Vec<Entry> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return Vec::new(),
    };
    let mut entries = Vec::new();
    for item in rd.flatten() {
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        if !opts.show_hidden && name.starts_with('.') {
            continue;
        }
        let is_symlink = fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        let meta = fs::metadata(&path).ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let is_file = meta.as_ref().map(|m| m.is_file()).unwrap_or(false);
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel_prefix, name)
        };
        if is_dir {
            let excluded = opts
                .excluded_dir_globs
                .iter()
                .any(|g| g.is_match(&name))
                || opts
                    .excluded_dir_regexes
                    .iter()
                    .any(|r| r.is_match(&name));
            if excluded {
                continue;
            }
        } else {
            if opts.directories_only {
                continue;
            }
            let excluded = opts
                .excluded_file_regexes
                .iter()
                .any(|r| r.is_match(&name));
            if excluded {
                continue;
            }
        }
        entries.push(Entry {
            name,
            rel,
            path,
            is_dir,
            is_file,
            is_symlink,
        });
    }
    entries
}

fn count_children(opts: &Options, dir: &Path) -> (u64, u64) {
    let mut files = 0u64;
    let mut dirs = 0u64;
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return (0, 0),
    };
    for item in rd.flatten() {
        let name = item.file_name();
        let name = name.to_string_lossy();
        if !opts.show_hidden && name.starts_with('.') {
            continue;
        }
        let path = item.path();
        let meta = fs::metadata(&path).ok();
        if meta.as_ref().map(|m| m.is_dir()).unwrap_or(false) {
            dirs += 1;
        } else {
            let is_file = meta.as_ref().map(|m| m.is_file()).unwrap_or(false);
            let is_link = fs::symlink_metadata(&path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            if is_file || is_link {
                files += 1;
            }
        }
    }
    (files, dirs)
}

fn read_times(path: &Path) -> TimeVals {
    match fs::metadata(path) {
        Ok(m) => TimeVals {
            modified: m.modified().ok(),
            accessed: m.accessed().ok(),
            created: m.created().ok(),
        },
        Err(_) => TimeVals::default(),
    }
}

fn entry_extension(entry: &Entry) -> String {
    if entry.is_file && entry.name.contains('.') {
        if let Some(pos) = entry.name.rfind('.') {
            if pos > 0 {
                return ascii_lower(&entry.name[pos + 1..]);
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dsa-render-{}-{}-{}",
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
    fn colored_renderer_uses_styles_and_gray_suffix() {
        let dir = temp_dir("color");
        fs::write(dir.join("a.txt"), b"a\n").unwrap();
        fs::create_dir(dir.join("sub")).unwrap();
        let opts = Options {
            show_hidden: false,
            directories_only: false,
            depth: 1,
            show_index: true,
            show_json: false,
            show_counts: false,
            show_size: false,
            show_lines: false,
            sort_keys: Vec::new(),
            sort_size: false,
            excluded_file_regexes: Vec::new(),
            excluded_dir_globs: Vec::new(),
            excluded_dir_regexes: Vec::new(),
            target: ".".to_string(),
        };
        let colors = Colors {
            file: "\x1b[31m".to_string(),
            folder: "\x1b[1;34m".to_string(),
            gray: "\x1b[90m",
            bold_white: "\x1b[1;37m",
            reset: "\x1b[0m",
            enabled: true,
        };
        let mut renderer = Renderer {
            opts: &opts,
            colors: &colors,
            base: dir.to_string_lossy().replace('\\', "/"),
            index_count: 0,
        };
        let mut out: Vec<u8> = Vec::new();
        renderer
            .render_text_tree(&dir, "", "", 1, &mut out)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1b[31ma.txt\x1b[0m"));
        assert!(text.contains("\x1b[1;34msub\x1b[0m\x1b[90m/\x1b[0m"));
        assert!(text.contains("[1] "));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_size_units() {
        assert_eq!(metrics::format_size(None), "N/A");
        assert_eq!(metrics::format_size(Some(0)), "0 B");
        assert_eq!(metrics::format_size(Some(1536)), "1 KB");
        assert_eq!(metrics::format_size(Some(1048576)), "1 MB");
    }
}
