use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::colors::Colors;
use crate::filter::{bin_match, bin_path_skipped, has_bin_pattern, isolate_match, strict_bin_match, MatchIndex};
use crate::metrics;
use crate::util::{ascii_lower, bash_quote, fold_cmp, has_control, join_posix, posix_display, text_width};
use crate::Options;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "vendor",
    ".codemap",
    ".docmap",
    "testdata",
    "pods",
    "build",
    "deriveddata",
    ".idea",
    ".vscode",
    "__pycache__",
    ".ds_store",
    "venv",
    ".venv",
    ".env",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".coverage",
    "htmlcov",
    ".tox",
    "dist",
    ".next",
    ".nuxt",
    "target",
    ".gradle",
    ".cargo",
    ".dart_tool",
    ".grammar-build",
    "grammars",
    "tmp",
    "temp",
    ".tmp",
    "cache",
    ".cache",
];

fn compact_ignored_dir(name: &str) -> bool {
    let lower = ascii_lower(name);
    IGNORED_DIRS.contains(&lower.as_str())
}

const NOISE_DIRS: &[&str] = &[
    "carthage",
    "coverage",
    "fixtures",
    "__snapshots__",
    ".xcassets",
];

const RECOGNIZED_SOURCE_EXTS: &[&str] = &[
    "go", "py", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "rs", "rb", "c", "h",
    "cpp", "hpp", "cc", "java", "swift", "dart", "sh", "bash", "bats", "kt", "kts", "cs", "php",
    "lua", "scala", "sc", "ex", "exs", "sol", "cue",
];

const EXCLUDED_CODE_EXTS: &[&str] = &[
    "", "md", "txt", "json", "lock", "sum", "mod", "csv", "xml", "svg", "png", "jpg", "jpeg",
    "gif", "ico", "woff", "woff2", "ttf", "eot", "map", "license", "log", "jsonl", "pid", "tmp",
    "bak", "out", "cache", "swp", "gitignore", "gitattributes", "editorconfig", "otf", "pdf",
    "mp3", "mp4", "zip", "exe", "dll", "so", "dylib", "o", "obj", "a", "lib", "pdb",
];

const NOISE_EXTS: &[&str] = &[
    "png", "jpg", "gif", "pdf", "otf", "ttf", "mp3", "mp4", "zip",
];

struct Node {
    name: String,
    path: String,
    parent: usize,
    is_file: bool,
    children: Vec<usize>,
    size: Option<u64>,
    lines: u64,
    is_binary: bool,
}

pub struct CompactResult {
    pub entries: u64,
    pub indexed: Vec<String>,
}

pub fn render(
    opts: &Options,
    colors: &Colors,
    target: &Path,
    root_name: &str,
    matches: &MatchIndex,
    out: &mut dyn Write,
) -> io::Result<CompactResult> {
    let bin_only = opts.bin_flag && !crate::bin_other_filters(opts);
    let bin_paths = if opts.bin_flag {
        collect_bin_paths(opts, target)
    } else {
        Vec::new()
    };
    let mut rel_paths;
    let auto_note;
    if bin_only {
        rel_paths = bin_paths;
        rel_paths.sort_by(|a, b| fold_cmp(a, b));
        auto_note = None;
    } else {
        let git_mode = is_git_work_tree(target);
        rel_paths = if git_mode {
            git_paths(opts, target)
        } else {
            plain_paths(opts, target)
        };
        rel_paths.sort_by(|a, b| fold_cmp(a, b));
        rel_paths = filter_paths(opts, target, rel_paths, matches, git_mode);
        auto_note = apply_auto_filter(opts, matches, &mut rel_paths, false);
        if opts.bin_flag {
            rel_paths.extend(bin_paths);
            rel_paths.sort_by(|a, b| fold_cmp(a, b));
            rel_paths.dedup();
        }
    }
    let (sizes, lines) = measure_paths(opts, target, &rel_paths);
    let mut nodes = build_tree(root_name, &rel_paths, &sizes, &lines);
    if opts.bin_flag {
        for idx in 1..nodes.len() {
            if nodes[idx].is_file {
                let full = target.join(&nodes[idx].path);
                nodes[idx].is_binary =
                    strict_bin_match(&nodes[idx].name, Some(&full));
            }
        }
    }
    if opts.show_size {
        for idx in 1..nodes.len() {
            if !nodes[idx].is_file {
                let full = target.join(&nodes[idx].path);
                nodes[idx].size = metrics::measure(&full, true, false).map(|(b, _)| b);
            }
        }
    }
    if opts.show_lines && opts.directories_only {
        for idx in 1..nodes.len() {
            if !nodes[idx].is_file {
                let full = target.join(&nodes[idx].path);
                let measured = if opts.bin_flag {
                    metrics::measure_skip_binaries(&full, false, true)
                } else {
                    metrics::measure(&full, false, true)
                };
                nodes[idx].lines = measured.map(|(_, l)| l).unwrap_or(0);
            }
        }
    }
    let mut subtree_has_bin = vec![false; nodes.len()];
    for idx in (0..nodes.len()).rev() {
        let has = if nodes[idx].is_file {
            nodes[idx].is_binary
        } else {
            nodes[idx]
                .children
                .iter()
                .any(|&child| subtree_has_bin[child])
        };
        subtree_has_bin[idx] = has;
    }
    let width = terminal_width();

    let root_shown = if has_control(root_name) {
        bash_quote(root_name)
    } else {
        root_name.to_string()
    };
    write!(
        out,
        "\n{}{}{}{}/{}\n",
        colors.folder, root_shown, colors.reset, colors.gray, colors.reset
    )?;

    let mut renderer = CompactRenderer {
        opts,
        colors,
        target,
        base: posix_display(target),
        width,
        nodes,
        subtree_has_bin,
        index_count: 0,
        entries: 0,
        indexed: Vec::new(),
    };
    renderer.render_node(0, "", 0, false, out)?;
    if let Some(note) = auto_note {
        write!(out, "{}{}{}\n", colors.gray, note, colors.reset)?;
    }
    Ok(CompactResult {
        entries: renderer.entries,
        indexed: renderer.indexed,
    })
}

/// Select file paths for summary mode using the normal listing filters,
/// including compact git/plain traversal, isolate/match/exclusions and
/// auto-filter (but without restricting to binaries).
pub fn selected_paths(opts: &Options, target: &Path, matches: &MatchIndex) -> Vec<String> {
    let git_mode = is_git_work_tree(target);
    let mut rel_paths = if git_mode {
        git_paths(opts, target)
    } else {
        plain_paths(opts, target)
    };
    rel_paths.sort_by(|a, b| fold_cmp(a, b));
    rel_paths = filter_paths(opts, target, rel_paths, matches, git_mode);
    let _ = apply_auto_filter(opts, matches, &mut rel_paths, true);
    rel_paths
}

fn is_git_work_tree(target: &Path) -> bool {
    let output = match Command::new("git")
        .arg("rev-parse")
        .arg("--is-inside-work-tree")
        .current_dir(target)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        Ok(o) => o,
        Err(_) => return false,
    };
    if !output.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim_end_matches(|c| c == '\r' || c == '\n') == "true"
}

fn git_paths(opts: &Options, target: &Path) -> Vec<String> {
    let mut cmd = Command::new("git");
    cmd.arg("ls-files").arg("-z").arg("--cached").arg("--others");
    if !opts.show_hidden {
        cmd.arg("--exclude-standard");
    }
    cmd.arg("--").arg(".");
    cmd.current_dir(target).stdin(Stdio::null()).stderr(Stdio::null());
    let output = match cmd.output() {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    parse_nul_paths(&output.stdout)
}

fn parse_nul_paths(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    for part in bytes.split(|&b| b == 0) {
        if part.is_empty() {
            continue;
        }
        out.push(String::from_utf8_lossy(part).into_owned());
    }
    out
}

fn plain_paths(opts: &Options, target: &Path) -> Vec<String> {
    let mut out = Vec::new();
    walk_plain(opts, target, "", &mut out);
    out
}

fn walk_plain(opts: &Options, dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return,
    };
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name == ".git" || (opts.auto_filter && compact_ignored_dir(&name)) {
            continue;
        }
        let ft = match item.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        let path = item.path();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };
        if opts.bin_flag && bin_path_skipped(&rel) {
            continue;
        }
        if ft.is_dir() {
            walk_plain(opts, &path, &rel, out);
        } else if ft.is_file() || ft.is_symlink() {
            out.push(rel);
        }
    }
}

fn collect_bin_paths(opts: &Options, target: &Path) -> Vec<String> {
    let mut out = Vec::new();
    walk_bin(opts, target, "", &mut out);
    out
}

fn walk_bin(opts: &Options, dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return,
    };
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if !opts.show_hidden && name.starts_with('.') {
            continue;
        }
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };
        if bin_path_skipped(&rel) {
            continue;
        }
        if !crate::project::path_in_scope(opts.bin_scope.as_ref(), &rel) {
            continue;
        }
        let ft = match item.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        let path = item.path();
        if ft.is_dir() {
            walk_bin(opts, &path, &rel, out);
        } else if (ft.is_file() || ft.is_symlink())
            && crate::project::file_in_scope(opts.bin_scope.as_ref(), &rel)
            && strict_bin_match(&name, Some(&path))
        {
            out.push(rel);
        }
    }
}

fn filter_paths(
    opts: &Options,
    target: &Path,
    rel_paths: Vec<String>,
    matches: &MatchIndex,
    check_exists: bool,
) -> Vec<String> {
    let need_parts = opts.auto_filter
        || !opts.excluded_dir_globs.is_empty()
        || !opts.excluded_dir_regexes.is_empty();
    let mut kept = Vec::new();
    for path in rel_paths {
        if path.is_empty() {
            continue;
        }
        if opts.bin_flag && bin_path_skipped(&path) {
            continue;
        }
        let full = target.join(&path);
        if check_exists && fs::symlink_metadata(&full).is_err() {
            continue;
        }
        let parts: Vec<&str> = if need_parts {
            path.split('/').collect()
        } else {
            vec![path.rsplit('/').next().unwrap_or(&path)]
        };
        if parts.is_empty() {
            continue;
        }
        let mut skip = false;
        if parts.len() > 1 {
            for part in &parts[..parts.len() - 1] {
                if opts.auto_filter && compact_ignored_dir(part) {
                    skip = true;
                    break;
                }
                if opts
                    .excluded_dir_globs
                    .iter()
                    .any(|g| g.is_match(part))
                {
                    skip = true;
                    break;
                }
                if opts
                    .excluded_dir_regexes
                    .iter()
                    .any(|r| r.is_match(part))
                {
                    skip = true;
                    break;
                }
            }
        }
        if skip {
            continue;
        }
        let name = parts[parts.len() - 1];
        if opts.excluded_file_regexes.iter().any(|r| r.is_match(name)) {
            continue;
        }
        if !matches.visible(&path) {
            continue;
        }
        if !opts.isolate_patterns.is_empty()
            && !isolate_match(&opts.isolate_patterns, name, Some(&full))
        {
            continue;
        }
        kept.push(path);
    }
    kept
}


fn bash_hash_bucket(key: &str) -> u32 {
    // Bash associative arrays iterate hash buckets in order; hash_string is
    // FNV-1 (multiply then xor) with a 1024-bucket initial table.
    let mut h: u32 = 2166136261;
    for &b in key.as_bytes() {
        h = h.wrapping_mul(16777619);
        h ^= b as u32;
    }
    h & 1023
}

fn extension_lower(name: &str) -> String {
    if let Some(pos) = name.rfind('.') {
        ascii_lower(&name[pos + 1..])
    } else {
        String::new()
    }
}

fn apply_auto_filter(
    opts: &Options,
    matches: &MatchIndex,
    rel_paths: &mut Vec<String>,
    preserve_md_txt_docs: bool,
) -> Option<String> {
    if !opts.auto_filter
        || !opts.isolate_patterns.is_empty()
        || matches.has_specs
        || rel_paths.is_empty()
    {
        return None;
    }
    let orig_len = rel_paths.len();
    let mut code_ext_counts: HashMap<String, u64> = HashMap::new();
    let mut noise_ext_counts: HashMap<String, u64> = HashMap::new();
    let mut noise_ext_order: Vec<String> = Vec::new();
    let mut noise_dirs_found: Vec<String> = Vec::new();
    for path in rel_paths.iter() {
        let name = path.rsplit('/').next().unwrap_or(path);
        let ext = extension_lower(name);
        if !EXCLUDED_CODE_EXTS.contains(&ext.as_str()) {
            *code_ext_counts.entry(ext.clone()).or_insert(0) += 1;
        }
        if NOISE_EXTS.contains(&ext.as_str()) {
            if !noise_ext_counts.contains_key(&ext) {
                noise_ext_order.push(ext.clone());
            }
            *noise_ext_counts.entry(ext.clone()).or_insert(0) += 1;
        }
        let parts: Vec<&str> = path.split('/').collect();
        for part in parts.iter().take(parts.len().saturating_sub(1)).take(2) {
            let lower = ascii_lower(part);
            if NOISE_DIRS.contains(&lower.as_str())
                && !noise_dirs_found
                    .iter()
                    .any(|p| ascii_lower(p) == lower)
            {
                noise_dirs_found.push((*part).to_string());
            }
        }
    }
    let mut only_exts: HashSet<String> = HashSet::new();
    if !code_ext_counts.is_empty() {
        let mut rows: Vec<(u64, String)> = code_ext_counts
            .iter()
            .map(|(k, v)| (*v, k.clone()))
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.as_bytes().cmp(b.1.as_bytes())));
        for (idx, (_, ext)) in rows.iter().enumerate() {
            if RECOGNIZED_SOURCE_EXTS.contains(&ext.as_str()) || idx < 5 {
                only_exts.insert(ext.clone());
            }
        }
    }
    let mut noise_exts_found: Vec<String> = Vec::new();
    let mut noise_keys: Vec<(String, usize)> = noise_ext_order
        .into_iter()
        .enumerate()
        .map(|(i, k)| (k, i))
        .collect();
    noise_keys.sort_by(|a, b| {
        bash_hash_bucket(&a.0)
            .cmp(&bash_hash_bucket(&b.0))
            .then_with(|| b.1.cmp(&a.1))
    });
    for (ext, _) in noise_keys {
        if noise_ext_counts.get(&ext).copied().unwrap_or(0) >= 10 {
            noise_exts_found.push(format!(".{}", ext));
        }
    }
    if only_exts.is_empty() && noise_dirs_found.is_empty() && noise_exts_found.is_empty() {
        return None;
    }
    let mut filtered = Vec::new();
    for path in rel_paths.iter() {
        let name = path.rsplit('/').next().unwrap_or(path);
        let ext = extension_lower(name);
        if !only_exts.is_empty()
            && !only_exts.contains(&ext)
            && !(preserve_md_txt_docs && (ext == "md" || ext == "txt"))
        {
            continue;
        }
        let parts: Vec<&str> = path.split('/').collect();
        let mut skip = false;
        if parts.len() > 1 {
            for part in &parts[..parts.len() - 1] {
                if noise_dirs_found
                    .iter()
                    .any(|p| ascii_lower(part) == ascii_lower(p))
                {
                    skip = true;
                    break;
                }
            }
        }
        if skip {
            continue;
        }
        filtered.push(path.clone());
    }
    let note = if filtered.len() < orig_len {
        let mut note = String::from("auto filter:");
        if !only_exts.is_empty() {
            let mut list: Vec<&String> = only_exts.iter().collect();
            list.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            note.push_str(" only ");
            for (i, ext) in list.iter().enumerate() {
                if i > 0 {
                    note.push(',');
                }
                note.push_str(ext);
            }
        }
        if !noise_dirs_found.is_empty() || !noise_exts_found.is_empty() {
            note.push_str(" exclude ");
            let mut first = true;
            for p in noise_dirs_found.iter().chain(noise_exts_found.iter()) {
                if !first {
                    note.push(',');
                }
                first = false;
                note.push_str(p);
            }
        }
        note.push_str("; drop -af to show everything");
        Some(note)
    } else {
        None
    };
    *rel_paths = filtered;
    note
}

fn measure_paths(
    opts: &Options,
    target: &Path,
    rel_paths: &[String],
) -> (Vec<Option<u64>>, Vec<u64>) {
    let n = rel_paths.len();
    let mut sizes: Vec<Option<u64>> = vec![None; n];
    let mut lines = vec![0u64; n];
    let bin_isolated = has_bin_pattern(&opts.isolate_patterns) || opts.bin_flag;
    if opts.show_size {
        for (i, rel) in rel_paths.iter().enumerate() {
            let full = target.join(rel);
            sizes[i] = metrics::measure(&full, true, false).map(|(b, _)| b);
        }
    } else if opts.show_lines {
        for (i, rel) in rel_paths.iter().enumerate() {
            let full = target.join(rel);
            sizes[i] = Some(fs::symlink_metadata(&full).map(|m| m.len()).unwrap_or(0));
        }
    } else if bin_isolated {
        for (i, rel) in rel_paths.iter().enumerate() {
            let full = target.join(rel);
            let name = rel.rsplit('/').next().unwrap_or(rel);
            let matched = if opts.bin_flag {
                strict_bin_match(name, Some(&full))
            } else {
                isolate_match(&opts.isolate_patterns, name, Some(&full))
            };
            if matched {
                sizes[i] = Some(fs::symlink_metadata(&full).map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    if opts.show_lines {
        for (i, rel) in rel_paths.iter().enumerate() {
            let full = target.join(rel);
            if opts.bin_flag && crate::filter::is_line_count_skipped(&full) {
                continue;
            }
            let cap_size = fs::symlink_metadata(&full).map(|m| m.len()).unwrap_or(0);
            if cap_size > 2 * 1024 * 1024 {
                continue;
            }
            let is_file = fs::metadata(&full).map(|m| m.is_file()).unwrap_or(false);
            if is_file {
                lines[i] = count_lines(&full);
            }
        }
    }
    (sizes, lines)
}

fn count_lines(path: &Path) -> u64 {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return 0,
    };
    let mut buf = [0u8; 64 * 1024];
    let mut count = 0u64;
    loop {
        match file.read(&mut buf) {
            Ok(0) => return count,
            Ok(n) => count += buf[..n].iter().filter(|&&b| b == b'\n').count() as u64,
            Err(_) => return 0,
        }
    }
}

fn build_tree(
    root_name: &str,
    rel_paths: &[String],
    sizes: &[Option<u64>],
    lines: &[u64],
) -> Vec<Node> {
    let mut nodes = vec![Node {
        name: root_name.to_string(),
        path: String::new(),
        parent: usize::MAX,
        is_file: false,
        children: Vec::new(),
        size: None,
        lines: 0,
        is_binary: false,
    }];
    let mut dir_ids: HashMap<String, usize> = HashMap::new();
    dir_ids.insert(String::new(), 0);
    for (i, rel) in rel_paths.iter().enumerate() {
        let parts: Vec<&str> = rel.split('/').collect();
        if parts.is_empty() {
            continue;
        }
        let mut parent = 0usize;
        let mut dir_path = String::new();
        for part in &parts[..parts.len().saturating_sub(1)] {
            if !dir_path.is_empty() {
                dir_path.push('/');
            }
            dir_path.push_str(part);
            if let Some(&id) = dir_ids.get(&dir_path) {
                parent = id;
            } else {
                let id = nodes.len();
                nodes.push(Node {
                    name: (*part).to_string(),
                    path: dir_path.clone(),
                    parent,
                    is_file: false,
                    children: Vec::new(),
                    size: None,
                    lines: 0,
                    is_binary: false,
                });
                nodes[parent].children.push(id);
                dir_ids.insert(dir_path.clone(), id);
                parent = id;
            }
        }
        let name = parts[parts.len() - 1].to_string();
        let id = nodes.len();
        nodes.push(Node {
            name,
            path: rel.clone(),
            parent,
            is_file: true,
            children: Vec::new(),
            size: sizes.get(i).copied().unwrap_or(None),
            lines: lines.get(i).copied().unwrap_or(0),
            is_binary: false,
        });
        nodes[parent].children.push(id);
    }
    nodes
}

fn terminal_width() -> i64 {
    if let Ok(raw) = env::var("COLUMNS") {
        if let Ok(v) = raw.trim().parse::<i64>() {
            if v > 0 {
                return v;
            }
        }
    }
    if let Ok(output) = Command::new("tput")
        .arg("cols")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        if let Ok(v) = text.trim().parse::<i64>() {
            if v > 0 {
                return v;
            }
        }
    }
    80
}

struct CompactRenderer<'a> {
    opts: &'a Options,
    colors: &'a Colors,
    target: &'a Path,
    base: String,
    width: i64,
    nodes: Vec<Node>,
    subtree_has_bin: Vec<bool>,
    index_count: u64,
    entries: u64,
    indexed: Vec<String>,
}

impl<'a> CompactRenderer<'a> {
    fn next_index_label(&mut self, id: usize) -> String {
        if self.opts.show_index {
            self.index_count += 1;
            self.indexed
                .push(join_posix(&self.base, &self.nodes[id].path));
            format!("[{}] ", self.index_count)
        } else {
            String::new()
        }
    }

    fn size_suffix(&self, id: usize) -> String {
        if !self.opts.show_size {
            return String::new();
        }
        format!(" {}", metrics::format_size(self.nodes[id].size))
    }

    fn bin_suffix(&self, id: usize) -> String {
        if self.opts.show_size {
            return String::new();
        }
        let node = &self.nodes[id];
        let matched = if self.opts.bin_flag {
            node.is_binary
        } else if has_bin_pattern(&self.opts.isolate_patterns) {
            let full = self.target.join(&node.path);
            bin_match(&node.name, Some(&full))
        } else {
            false
        };
        if !matched {
            return String::new();
        }
        format_bin_size(node.size.unwrap_or(0))
    }

    fn render_node(
        &mut self,
        node_id: usize,
        prefix: &str,
        level: i64,
        binary_focus: bool,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let children = self.nodes[node_id].children.clone();
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for id in children {
            if self.nodes[id].is_file {
                files.push(id);
            } else {
                dirs.push(id);
            }
        }
        if binary_focus {
            dirs.retain(|&id| self.subtree_has_bin[id]);
            files.retain(|&id| self.nodes[id].is_binary);
        }
        if self.opts.directories_only {
            if self.opts.bin_flag {
                files.retain(|&id| self.nodes[id].is_binary);
            } else {
                files.clear();
            }
        }
        let depth_cap: i64 = if self.opts.depth_given {
            self.opts.depth as i64
        } else {
            -1
        };
        for (i, &id) in dirs.iter().enumerate() {
            let last_dir = i + 1 == dirs.len();
            let (connector, continuation) = if last_dir && files.is_empty() {
                ("╰── ", "    ")
            } else {
                ("├── ", "│   ")
            };
            let mut merged = self.nodes[id].name.clone();
            let mut current = id;
            loop {
                let kids = self.nodes[current].children.clone();
                if kids.len() == 1 && !self.nodes[kids[0]].is_file {
                    current = kids[0];
                    merged.push('/');
                    merged.push_str(&self.nodes[current].name);
                } else {
                    break;
                }
            }
            let kids = self.nodes[current].children.clone();
            if !self.opts.directories_only
                && kids.len() == 1
                && self.nodes[kids[0]].is_file
            {
                let file_id = kids[0];
                let mut label = self.nodes[file_id].name.clone();
                if has_control(&label) {
                    label = bash_quote(&label);
                }
                let merged_shown = if has_control(&merged) {
                    bash_quote(&merged)
                } else {
                    merged
                };
                let binary = self.nodes[file_id].is_binary;
                let mut suffix = String::new();
                let mut suffix_color = self.colors.gray;
                if self.opts.show_lines && !(self.opts.bin_flag && binary) {
                    let lines = self.nodes[file_id].lines;
                    suffix = format!(" {}L", lines);
                    if lines > 3000 {
                        suffix_color = self.colors.bold_white;
                    }
                }
                suffix.push_str(&self.bin_suffix(file_id));
                if binary {
                    suffix_color = self.colors.bold_yellow;
                }
                let size_suffix = self.size_suffix(file_id);
                let size_color = if binary {
                    self.colors.bold_yellow
                } else {
                    self.colors.gray
                };
                let file_color = if binary {
                    self.colors.bold_yellow
                } else {
                    self.colors.file.as_str()
                };
                let index_label = self.next_index_label(file_id);
                write!(
                    out,
                    "{}{}{}{}{}/{}{}{}{}",
                    prefix,
                    connector,
                    index_label,
                    self.colors.folder,
                    merged_shown,
                    self.colors.reset,
                    file_color,
                    label,
                    self.colors.reset
                )?;
                if !size_suffix.is_empty() {
                    write!(
                        out,
                        "{}{}{}",
                        size_color, size_suffix, self.colors.reset
                    )?;
                }
                if !suffix.is_empty() {
                    write!(
                        out,
                        "{}{}{}",
                        suffix_color, suffix, self.colors.reset
                    )?;
                }
                writeln!(out)?;
                self.entries += 1;
                continue;
            }
            let shown = if has_control(&merged) {
                bash_quote(&merged)
            } else {
                merged
            };
            let index_label = self.next_index_label(current);
            write!(
                out,
                "{}{}{}{}{}{}/",
                prefix,
                connector,
                index_label,
                self.colors.folder,
                shown,
                self.colors.reset
            )?;
            let size_suffix = self.size_suffix(current);
            if !size_suffix.is_empty() {
                write!(
                    out,
                    "{}{}{}",
                    self.colors.gray, size_suffix, self.colors.reset
                )?;
            }
            if self.opts.show_lines && self.opts.directories_only {
                let lines = self.nodes[current].lines;
                let lines_color = if lines > 3000 {
                    self.colors.bold_white
                } else {
                    self.colors.gray
                };
                write!(
                    out,
                    "{}{}{}",
                    lines_color,
                    format!(" {}L", lines),
                    self.colors.reset
                )?;
            }
            writeln!(out)?;
            self.entries += 1;
            if depth_cap >= 0 && level >= depth_cap && !binary_focus {
                let mut hidden_dirs = 0u64;
                let mut hidden_files = 0u64;
                let mut all_chains = true;
                let mut binary_kids = Vec::new();
                for &kid in &kids {
                    if self.opts.bin_flag
                        && !self.nodes[kid].is_file
                        && self.subtree_has_bin[kid]
                    {
                        binary_kids.push(kid);
                        all_chains = false;
                        continue;
                    }
                    if self.nodes[kid].is_file {
                        hidden_files += 1;
                        all_chains = false;
                    } else {
                        hidden_dirs += 1;
                        let mut probe = kid;
                        loop {
                            let pk = &self.nodes[probe].children;
                            if pk.len() == 1 && !self.nodes[pk[0]].is_file {
                                probe = pk[0];
                            } else {
                                break;
                            }
                        }
                        let probe_kids = &self.nodes[probe].children;
                        if self.opts.directories_only
                            || probe_kids.len() != 1
                            || !self.nodes[probe_kids[0]].is_file
                        {
                            all_chains = false;
                        }
                    }
                }
                for kid in binary_kids {
                    let child_prefix = format!("{}{}", prefix, continuation);
                    self.render_node(kid, &child_prefix, level + 1, true, out)?;
                }
                if all_chains && !kids.is_empty() {
                    let child_prefix = format!("{}{}", prefix, continuation);
                    self.render_node(current, &child_prefix, level + 1, binary_focus, out)?;
                } else if hidden_dirs > 0 || hidden_files > 0 {
                    let mut parts = String::new();
                    if hidden_dirs == 1 {
                        parts.push_str("1 directory");
                    } else if hidden_dirs > 1 {
                        parts.push_str(&format!("{} directories", hidden_dirs));
                    }
                    if hidden_files == 1 {
                        if !parts.is_empty() {
                            parts.push_str(", ");
                        }
                        parts.push_str("1 file");
                    } else if hidden_files > 1 {
                        if !parts.is_empty() {
                            parts.push_str(", ");
                        }
                        parts.push_str(&format!("{} files", hidden_files));
                    }
                    write!(
                        out,
                        "{}{}╰── {}... {}{}\n",
                        prefix,
                        continuation,
                        self.colors.gray,
                        parts,
                        self.colors.reset
                    )?;
                }
            } else {
                let child_prefix = format!("{}{}", prefix, continuation);
                self.render_node(current, &child_prefix, level + 1, binary_focus, out)?;
            }
        }
        if !files.is_empty() {
            self.render_grid(prefix, &files, out)?;
        }
        Ok(())
    }

    fn render_grid(
        &mut self,
        prefix: &str,
        ids: &[usize],
        out: &mut dyn Write,
    ) -> io::Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let names: Vec<String> = ids.iter().map(|&id| self.nodes[id].name.clone()).collect();
        let parent_id = self.nodes[ids[0]].parent;
        let parent_name = if parent_id < self.nodes.len() {
            self.nodes[parent_id].name.clone()
        } else {
            String::new()
        };
        let mut subject_of: HashMap<usize, String> = HashMap::new();
        let mut tests_of: HashMap<String, u64> = HashMap::new();
        let mut folded = 0u64;
        let mut orphans = 0u64;
        for (i, &id) in ids.iter().enumerate() {
            let name = &names[i];
            let lower = ascii_lower(name);
            let candidate = lower.ends_with("_test.go")
                || (lower.starts_with("test_") && lower.ends_with(".py"))
                || lower.ends_with("_test.py")
                || lower.contains(".test.")
                || lower.contains(".spec.");
            if !candidate {
                continue;
            }
            if let Some(subject) = test_subject(name, &names) {
                if subject.is_empty() {
                    orphans += 1;
                    subject_of.insert(id, String::new());
                } else {
                    *tests_of.entry(subject.clone()).or_insert(0) += 1;
                    folded += 1;
                    subject_of.insert(id, subject);
                }
            }
        }
        let parent_lower = ascii_lower(&parent_name);
        let mut list_orphans = matches!(
            parent_lower.as_str(),
            "test" | "tests" | "__tests__" | "spec" | "specs"
        );
        if folded == 0 {
            list_orphans = true;
        }
        let mut kept: Vec<usize> = Vec::new();
        for &id in ids {
            if let Some(subj) = subject_of.get(&id) {
                if subj.is_empty() && list_orphans {
                    kept.push(id);
                }
            } else {
                kept.push(id);
            }
        }
        if list_orphans {
            orphans = 0;
        }
        let mut key_of: HashMap<usize, String> = HashMap::new();
        let mut run_members: HashMap<String, u64> = HashMap::new();
        let mut run_has_binary: HashSet<String> = HashSet::new();
        for &id in &kept {
            let name = self.nodes[id].name.clone();
            if tests_of.get(&name).copied().unwrap_or(0) == 0 {
                let (key, varied) = compact_run_key(&name);
                if varied {
                    key_of.insert(id, key.clone());
                    if self.nodes[id].is_binary {
                        run_has_binary.insert(key.clone());
                    }
                    *run_members.entry(key).or_insert(0) += 1;
                }
            }
        }
        let mut items: Vec<String> = Vec::new();
        let mut item_binary: Vec<bool> = Vec::new();
        let mut size_suffixes: Vec<String> = Vec::new();
        let mut suffixes: Vec<String> = Vec::new();
        let mut suffix_colors: Vec<&'static str> = Vec::new();
        let mut run_emitted: HashSet<String> = HashSet::new();
        for &id in &kept {
            let name = self.nodes[id].name.clone();
            if let Some(key) = key_of.get(&id).cloned() {
                let count = run_members.get(&key).copied().unwrap_or(0);
                if count >= 4 {
                    if !run_emitted.contains(&key) {
                        run_emitted.insert(key.clone());
                        let mut label = format!("{} ×{}", key, count);
                        if has_control(&label) {
                            label = bash_quote(&label);
                        }
                        items.push(label);
                        item_binary.push(run_has_binary.contains(&key));
                        size_suffixes.push(String::new());
                        suffixes.push(String::new());
                        suffix_colors.push("");
                    }
                    continue;
                }
            }
            let mut label = name.clone();
            if has_control(&label) {
                label = bash_quote(&label);
            }
            let index_label = self.next_index_label(id);
            label = format!("{}{}", index_label, label);
            let binary = self.nodes[id].is_binary;
            let size_suffix = self.size_suffix(id);
            let mut suffix = String::new();
            let mut suffix_color = self.colors.gray;
            if self.opts.show_lines && !(self.opts.bin_flag && binary) {
                let lines = self.nodes[id].lines;
                suffix = format!(" {}L", lines);
                if lines > 3000 {
                    suffix_color = self.colors.bold_white;
                }
            }
            suffix.push_str(&self.bin_suffix(id));
            if binary {
                suffix_color = self.colors.bold_yellow;
            }
            let count = tests_of.get(&name).copied().unwrap_or(0);
            if count == 1 {
                suffix.push_str(" (+1 test)");
            } else if count > 1 {
                suffix.push_str(&format!(" (+{} tests)", count));
            }
            items.push(label);
            item_binary.push(binary);
            size_suffixes.push(size_suffix);
            suffixes.push(suffix);
            suffix_colors.push(suffix_color);
        }
        if orphans == 1 {
            items.push("+1 other test".to_string());
            item_binary.push(false);
            size_suffixes.push(String::new());
            suffixes.push(String::new());
            suffix_colors.push("");
        } else if orphans > 1 {
            items.push(format!("+{} other tests", orphans));
            item_binary.push(false);
            size_suffixes.push(String::new());
            suffixes.push(String::new());
            suffix_colors.push("");
        }
        if items.is_empty() {
            return Ok(());
        }
        self.entries += items.len() as u64;
        let widths: Vec<usize> = items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                text_width(&format!(
                    "{}{}{}",
                    item, size_suffixes[i], suffixes[i]
                ))
            })
            .collect();
        let prefix_chars = prefix.len() as i64;
        let mut available = self.width - prefix_chars - 4;
        if available < 40 {
            available = 40;
        }
        let max_width = widths.iter().copied().max().unwrap_or(0) as i64;
        let mut col_width = max_width + 1;
        if widths.len() >= 5 && available / col_width < 2 {
            let mut sorted = widths.clone();
            sorted.sort_unstable_by(|a, b| b.cmp(a));
            let limit = (sorted.len() / 10).max(1);
            for k in 1..=limit {
                if k < sorted.len() {
                    let candidate = sorted[k] as i64 + 1;
                    if available / candidate >= 2 {
                        col_width = candidate;
                        break;
                    }
                }
            }
        }
        let mut cols = available / col_width;
        if cols < 1 {
            cols = 1;
        }
        if cols > items.len() as i64 {
            cols = items.len() as i64;
        }
        let mut row = 0usize;
        if max_width < col_width {
            let rows = (items.len() as i64 + cols - 1) / cols;
            for r in 0..rows {
                let mut cells = Vec::new();
                for col in 0..cols {
                    let idx = col * rows + r;
                    if idx < items.len() as i64 {
                        cells.push(idx as usize);
                    }
                }
                self.grid_row(
                    &mut row,
                    &cells,
                    prefix,
                    &items,
                    &item_binary,
                    &size_suffixes,
                    &suffixes,
                    &suffix_colors,
                    &widths,
                    col_width,
                    out,
                )?;
            }
        } else {
            let mut cells = Vec::new();
            for i in 0..items.len() {
                if widths[i] as i64 >= col_width {
                    if !cells.is_empty() {
                        self.grid_row(
                            &mut row,
                            &cells,
                            prefix,
                            &items,
                            &item_binary,
                            &size_suffixes,
                            &suffixes,
                            &suffix_colors,
                            &widths,
                            col_width,
                            out,
                        )?;
                        cells.clear();
                    }
                    self.grid_row(
                        &mut row,
                        &[i],
                        prefix,
                        &items,
                        &item_binary,
                        &size_suffixes,
                        &suffixes,
                        &suffix_colors,
                        &widths,
                        col_width,
                        out,
                    )?;
                    continue;
                }
                cells.push(i);
                if cells.len() as i64 == cols {
                    self.grid_row(
                        &mut row,
                        &cells,
                        prefix,
                        &items,
                        &item_binary,
                        &size_suffixes,
                        &suffixes,
                        &suffix_colors,
                        &widths,
                        col_width,
                        out,
                    )?;
                    cells.clear();
                }
            }
            if !cells.is_empty() {
                self.grid_row(
                    &mut row,
                    &cells,
                    prefix,
                    &items,
                    &item_binary,
                    &size_suffixes,
                    &suffixes,
                    &suffix_colors,
                    &widths,
                    col_width,
                    out,
                )?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn grid_row(
        &self,
        row: &mut usize,
        cells: &[usize],
        prefix: &str,
        items: &[String],
        item_binary: &[bool],
        size_suffixes: &[String],
        suffixes: &[String],
        suffix_colors: &[&'static str],
        widths: &[usize],
        col_width: i64,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let lead = if *row == 0 {
            format!("{}╰── ", prefix)
        } else {
            format!("{}    ", prefix)
        };
        write!(out, "{}", lead)?;
        for &c in cells {
            let item_color = if item_binary[c] {
                self.colors.bold_yellow
            } else {
                self.colors.file.as_str()
            };
            let size_color = if item_binary[c] {
                self.colors.bold_yellow
            } else {
                self.colors.gray
            };
            write!(
                out,
                "{}{}{}",
                item_color, items[c], self.colors.reset
            )?;
            if !size_suffixes[c].is_empty() {
                write!(
                    out,
                    "{}{}{}",
                    size_color, size_suffixes[c], self.colors.reset
                )?;
            }
            if !suffixes[c].is_empty() {
                write!(
                    out,
                    "{}{}{}",
                    suffix_colors[c], suffixes[c], self.colors.reset
                )?;
            }
            let pad = col_width - widths[c] as i64;
            if pad > 0 {
                for _ in 0..pad {
                    out.write_all(b" ")?;
                }
            }
        }
        out.write_all(b"\n")?;
        *row += 1;
        Ok(())
    }
}

fn format_bin_size(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut bytes = size;
    let mut unit = 0usize;
    while bytes >= 1024 && unit < UNITS.len() - 1 {
        bytes /= 1024;
        unit += 1;
    }
    if unit == 0 {
        format!(" {} B", size)
    } else {
        let divisor = 1024u64.pow(unit as u32);
        let whole = size / divisor;
        let rem = size % divisor;
        let tenth = (rem as u128 * 10 / divisor as u128) as u64;
        format!(" {}.{} {}", whole, tenth, UNITS[unit])
    }
}

fn compact_run_key(name: &str) -> (String, bool) {
    let (stem, ext) = match name.rfind('.') {
        Some(pos) if pos > 0 => (&name[..pos], &name[pos..]),
        _ => (name, ""),
    };
    if !stem.bytes().any(|b| b.is_ascii_digit()) {
        return (format!("{}{}", stem, ext), false);
    }
    if let Some(letters) = letters_then_digits(stem) {
        return (format!("{}*{}", letters, ext), true);
    }
    if !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return (format!("*{}", ext), true);
    }
    let mut token = String::new();
    let mut key = String::new();
    let mut varied = false;
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() {
            token.push(ch);
        } else {
            flush_run_token(&mut token, &mut key, &mut varied);
            key.push(ch);
        }
    }
    flush_run_token(&mut token, &mut key, &mut varied);
    loop {
        let bytes = key.as_bytes();
        let mut found: Option<(usize, usize)> = None;
        for i in 0..bytes.len() {
            if bytes[i] != b'*' {
                continue;
            }
            let mut j = i + 1;
            while j + 1 < bytes.len()
                && matches!(bytes[j], b'-' | b'_' | b'.' | b':')
                && bytes[j + 1] == b'*'
            {
                j += 2;
            }
            if j > i + 1 {
                found = Some((i, j));
                break;
            }
        }
        match found {
            Some((i, j)) => key.replace_range(i..j, "*"),
            None => break,
        }
    }
    key.push_str(ext);
    (key, varied)
}

fn letters_then_digits(token: &str) -> Option<String> {
    let bytes = token.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i < 2 || i == bytes.len() {
        return None;
    }
    if !bytes[i..].iter().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(token[..i].to_string())
}

fn flush_run_token(token: &mut String, key: &mut String, varied: &mut bool) {
    if token.is_empty() {
        return;
    }
    if token.bytes().any(|b| b.is_ascii_digit()) {
        *varied = true;
        if let Some(letters) = letters_then_digits(token) {
            key.push_str(&letters);
            key.push('*');
        } else {
            key.push('*');
        }
    } else {
        key.push_str(token);
    }
    token.clear();
}

fn test_subject(name: &str, siblings: &[String]) -> Option<String> {
    let lower = ascii_lower(name);
    if lower.ends_with("_test.go") {
        let stem0 = name.strip_suffix("_test.go").unwrap_or(name).to_string();
        let mut stem = stem0;
        while !stem.is_empty() {
            let wanted = format!("{}.go", stem);
            for candidate in siblings {
                if candidate.eq_ignore_ascii_case(&wanted) {
                    return Some(candidate.clone());
                }
            }
            if !stem.contains('_') {
                break;
            }
            if let Some(pos) = stem.rfind('_') {
                stem.truncate(pos);
            }
            if stem.is_empty() {
                break;
            }
        }
        return Some(String::new());
    }
    if lower.starts_with("test_") && lower.ends_with(".py") {
        let mut stem = name.strip_prefix("test_").unwrap_or(name).to_string();
        if let Some(s) = stem.strip_suffix(".py") {
            stem = s.to_string();
        }
        if stem.is_empty() {
            return None;
        }
        let wanted = format!("{}.py", stem);
        for candidate in siblings {
            if candidate.eq_ignore_ascii_case(&wanted) {
                return Some(candidate.clone());
            }
        }
        return Some(String::new());
    }
    if lower.ends_with("_test.py") {
        let stem = name.strip_suffix("_test.py").unwrap_or("").to_string();
        if stem.is_empty() {
            return None;
        }
        let wanted = format!("{}.py", stem);
        for candidate in siblings {
            if candidate.eq_ignore_ascii_case(&wanted) {
                return Some(candidate.clone());
            }
        }
        return Some(String::new());
    }
    if lower.contains(".test.") || lower.contains(".spec.") {
        let pos = match name.rfind('.') {
            Some(p) => p,
            None => return None,
        };
        let ext = &name[pos..];
        let mut stem = name.strip_suffix(ext).unwrap_or(name).to_string();
        if let Some(s) = stem.strip_suffix(".test") {
            stem = s.to_string();
        }
        if let Some(s) = stem.strip_suffix(".spec") {
            stem = s.to_string();
        }
        if stem.is_empty() || stem == name {
            return None;
        }
        let wanted = format!("{}{}", stem, ext);
        for candidate in siblings {
            if candidate.eq_ignore_ascii_case(&wanted) {
                return Some(candidate.clone());
            }
        }
        for ext2 in [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs"] {
            let wanted = format!("{}{}", stem, ext2);
            for candidate in siblings {
                if candidate.eq_ignore_ascii_case(&wanted) {
                    return Some(candidate.clone());
                }
            }
        }
        return Some(String::new());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glob::GlobMatcher;

    #[test]
    fn run_key_shapes_match_bash() {
        assert_eq!(compact_run_key("report-1.md"), ("report-*.md".to_string(), true));
        assert_eq!(compact_run_key("report-2.md"), ("report-*.md".to_string(), true));
        assert_eq!(compact_run_key("file12"), ("file*".to_string(), true));
        assert_eq!(compact_run_key("v1.2"), ("*.2".to_string(), true));
        assert_eq!(compact_run_key("plain.md"), ("plain.md".to_string(), false));
        assert_eq!(compact_run_key("foo-1_2.md"), ("foo-*.md".to_string(), true));
        assert_eq!(compact_run_key(".gitignore"), (".gitignore".to_string(), false));
    }

    #[test]
    fn test_subject_rules_match_bash() {
        let sib = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let helpers = sib(&["helper_extra_test.go", "helper.go", "helper_test.go", "other.go"]);
        assert_eq!(test_subject("helper_test.go", &helpers).as_deref(), Some("helper.go"));
        assert_eq!(
            test_subject("helper_extra_test.go", &helpers).as_deref(),
            Some("helper.go")
        );
        let py = sib(&["app.py", "test_app.py"]);
        assert_eq!(test_subject("test_app.py", &py).as_deref(), Some("app.py"));
        assert_eq!(test_subject("test_.py", &py), None);
        let web = sib(&["widget.test.ts", "widget.ts"]);
        assert_eq!(
            test_subject("widget.test.ts", &web).as_deref(),
            Some("widget.ts")
        );
        let specs = sib(&["widget.spec.ts", "widget.ts"]);
        assert_eq!(
            test_subject("widget.spec.ts", &specs).as_deref(),
            Some("widget.ts")
        );
        assert_eq!(
            test_subject("orphan_test.go", &sib(&["orphan_test.go"])).as_deref(),
            Some("")
        );
    }

    #[test]
    fn bin_size_units_match_compact_format() {
        assert_eq!(format_bin_size(0), " 0 B");
        assert_eq!(format_bin_size(1023), " 1023 B");
        assert_eq!(format_bin_size(1024), " 1.0 KB");
        assert_eq!(format_bin_size(1536), " 1.5 KB");
        assert_eq!(format_bin_size(1024 * 1024), " 1.0 MB");
        assert_eq!(format_bin_size(1024 * 1024 + 512 * 1024), " 1.5 MB");
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dsa-compact-{}-{}-{}",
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

    fn compact_opts(show_lines: bool, show_index: bool) -> Options {
        Options {
            show_hidden: false,
            directories_only: false,
            depth: 0,
            show_index,
            show_json: false,
            show_counts: false,
            show_size: false,
            show_lines,
            sort_keys: Vec::new(),
            sort_size: false,
            excluded_file_regexes: Vec::new(),
            excluded_dir_globs: Vec::new(),
            excluded_dir_regexes: Vec::new(),
            compact: true,
            auto_filter: false,
            depth_given: false,
            isolate_patterns: Vec::new(),
            match_specs: Vec::new(),
            target: ".".to_string(),
            out_file: None,
            index_vars_file: None,
            index_shell: crate::indexvars::Shell::Bash,
            bin_flag: false,
            bin_scope: None,
            summary: false,
        }
    }

    #[test]
    fn compact_colors_highlight_long_lines_bold_white() {
        let dir = temp_dir("color");
        fs::write(dir.join("big.txt"), vec![b'\n'; 3001]).unwrap();
        fs::write(dir.join("small.txt"), b"x\n").unwrap();
        let opts = compact_opts(true, true);
        let colors = Colors {
            file: "\x1b[32m".to_string(),
            folder: "\x1b[1;32m".to_string(),
            gray: "\x1b[90m",
            bold_white: "\x1b[1;37m",
            bold_yellow: "\x1b[1;33m",
            reset: "\x1b[0m",
            enabled: true,
        };
        let matches = MatchIndex::empty();
        let mut out: Vec<u8> = Vec::new();
        render(&opts, &colors, &dir, "color", &matches, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1b[1;32mcolor\x1b[0m"));
        assert!(text.contains("\x1b[1;37m 3001L\x1b[0m"));
        assert!(text.contains("\x1b[32m[1] big.txt\x1b[0m"));
        assert!(text.contains("\x1b[90m 1L\x1b[0m"));
        assert!(text.contains("[1] "));
        assert!(text.contains("[2] "));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compact_sizes_use_gray_and_combine_with_lines() {
        let dir = temp_dir("sizes");
        fs::write(dir.join("big.txt"), vec![b'\n'; 3001]).unwrap();
        fs::write(dir.join("small.txt"), b"abc\n").unwrap();
        fs::create_dir(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/a.txt"), b"aa\n").unwrap();
        fs::write(dir.join("sub/b.txt"), b"bb\n").unwrap();
        let mut opts = compact_opts(true, false);
        opts.show_size = true;
        let colors = Colors {
            file: "\x1b[32m".to_string(),
            folder: "\x1b[1;32m".to_string(),
            gray: "\x1b[90m",
            bold_white: "\x1b[1;37m",
            bold_yellow: "\x1b[1;33m",
            reset: "\x1b[0m",
            enabled: true,
        };
        let matches = MatchIndex::empty();
        let mut out: Vec<u8> = Vec::new();
        render(&opts, &colors, &dir, "sizes", &matches, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1b[90m 6 B\x1b[0m"), "directory size suffix: {}", text);
        assert!(
            text.contains("\x1b[90m 2 KB\x1b[0m\x1b[1;37m 3001L\x1b[0m"),
            "size + long-line suffixes: {}",
            text
        );
        assert!(
            text.contains("\x1b[90m 4 B\x1b[0m\x1b[90m 1L\x1b[0m"),
            "size + line suffixes: {}",
            text
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compact_binary_is_bold_yellow_and_bypasses_isolate() {
        let dir = temp_dir("bin-color");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("target/debug")).unwrap();
        fs::write(dir.join("src/main.rs"), b"fn main() {\n}\n").unwrap();
        fs::write(dir.join("target/debug/app.exe"), b"MZ\x90\x00").unwrap();
        let mut opts = compact_opts(false, false);
        opts.bin_flag = true;
        opts.show_lines = true;
        crate::filter::isolate_add(&mut opts.isolate_patterns, "*.rs");
        let colors = Colors {
            file: "\x1b[32m".to_string(),
            folder: "\x1b[1;32m".to_string(),
            gray: "\x1b[90m",
            bold_white: "\x1b[1;37m",
            bold_yellow: "\x1b[1;33m",
            reset: "\x1b[0m",
            enabled: true,
        };
        let matches = MatchIndex::empty();
        let mut out: Vec<u8> = Vec::new();
        render(&opts, &colors, &dir, "root", &matches, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1b[1;33mapp.exe\x1b[0m"), "binary color: {}", text);
        assert!(
            text.contains("\x1b[1;33m 4 B\x1b[0m"),
            "binary size suffix color: {}",
            text
        );
        assert!(!text.contains("0L"), "binary line count must not be shown: {}", text);
        assert!(text.contains("\x1b[32mmain.rs\x1b[0m"), "non-binary stays file color: {}", text);
        assert!(!text.contains("\x1b[1;33mmain.rs"), "non-binary colored binary: {}", text);

        // Without other filters, -bin shows only the binary.
        let mut only = compact_opts(false, false);
        only.bin_flag = true;
        let mut out2: Vec<u8> = Vec::new();
        render(&only, &colors, &dir, "root", &matches, &mut out2).unwrap();
        let text2 = String::from_utf8(out2).unwrap();
        assert!(text2.contains("app.exe"), "bin-only missing binary: {}", text2);
        assert!(!text2.contains("main.rs"), "bin-only included source: {}", text2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn isolate_glob_matching_is_case_insensitive() {
        let g = GlobMatcher::new("*.md");
        assert!(g.is_match("README.MD"));
        assert!(!g.is_match("README.mdx"));
    }
}
