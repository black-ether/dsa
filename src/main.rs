mod colors;
mod compact;
mod filter;
mod glob;
mod indexvars;
mod mapconfig;
mod metrics;
mod project;
mod remote;
mod repo;
mod summary;
mod update;
mod util;

use std::cmp::Ordering;
use std::collections::HashMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use colors::Colors;
use filter::{bin_path_skipped, isolate_match, strict_bin_match, IsolatePattern, MatchIndex, MatchSpec};
use project::BinScope;
use glob::GlobMatcher;
use regex::{Regex, RegexBuilder};
use util::{ascii_lower, bash_quote, display_name, env_path, fold_cmp, join_posix, json_string, posix_display};

const HELP: &str = concat!(
    r#"Usage
  dsa [OPTIONS] [PATH]
  dsa [OPTIONS] -- PATH
  dsa map NAME [PATH]
  dsa repo [PATH|OWNER/REPO|URL]

List a directory as a tree. PATH defaults to the current directory.
A PATH that is not a local directory but looks like a GitHub repository
(OWNER/REPO or a github.com URL) is cloned once into temp/ under the dsa
repo and then listed like a local directory; later runs reuse that clone.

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
  -s, --sizes    Show file sizes and recursive folder sizes. In compact
                 mode, adds gray size suffixes instead.
  --lines        Show file newline counts as L<number>, like wc -l.
                 With -d, directories show the recursive total of their
                 contained files.
  -bin, --bin    Show built binary files and the folders that contain
                 them, with sizes on the binary files. Combined with
                 filters (-is, -af, -mf/-mfd, exclusions) or -d, binaries
                 bypass those filters and are added to the filtered view.
                 Binary rows are bold yellow when colour is enabled.
                 Detects the project type by dominant tokei language line
                 share and searches its conventional output dirs (Rust:
                 target/release only; Go: bin/dist/build; C/C++: build/
                 bin/dist/out; Zig: zig-out/bin; etc.). Unknown project
                 types fall back to scanning the tree. Skips build-cache
                 intermediates (Cargo target build/deps, __pycache__/
                 .pyc/rlib/pdb, node_modules). Detects executable/shared
                 binary extensions plus ELF, Mach-O, PE and wasm magic
                 bytes on every platform; always searches all depths and
                 ignores -l for binaries. With --lines, binary files are
                 excluded from line counts (only their size is shown).
                 Add -s for
                 folder sizes.
  -sum, --sum, --summary
                 Append a bare two-line repository line summary to the
                 view: production, tests, docs and comments with
                 percentages of total lines, then the total. Uses tokei
                 language/comment counts; docs files count as docs (with
                 -af, only .md and .txt docs are counted), tests include
                 path-classified test files/dirs plus inline Rust
                 #[cfg(test)] modules, and blank lines in code files stay
                 with production/tests. Respects -a, -is, -x*, -mf/-mfd and
                 -af (also with -c). With -j the output is a JSON object
                 with Summary and Entries.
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

  Supply multiple patterns with a comma-separated list (spaces around
  items are trimmed and empty items are ignored), e.g.
  -xd "tasks,*_tests", or repeat the flag. Matching is case-insensitive
  and applies at every depth. Regexes use Rust regex syntax. Excluded
  directories are skipped during traversal. Folder counts and sizes
  measure folder contents before exclusions.

Other options
  -c, --compact  Clean concise whole-repo tree: directories first,
                 single-child directory chains flattened onto one
                 line, each directory's files packed into a column
                 grid, runs of similarly named files collapsed
                 (report-*.md x7), and test files folded into the
                 file they test (helper.go (+1 test)). No counts or
                 summary header; sizes only with -s. Inside a git repo the file
                 list is git's (tracked + untracked, .gitignore
                 respected); elsewhere it is a plain walk.
                 Dot-directories are included; -a also includes
                 gitignored files (target/ and friends), which are
                 otherwise left out. Unlimited depth by default;
                 -l LEVEL caps it and hidden levels are summarised.
                 Combine with -s for gray size suffixes (recursive
                 folder sizes, matching -s units), with --lines for
                 line counts (dark gray, bold white over 3000 lines;
                 with -d, directories show recursive totals), with
                 both to show both, or with -i to number entries
                 in display order (collapsed runs and folded tests
                 get no number). Cannot combine with -j, -f or -sp.
  -af, --auto-filter
                 With -c: codemap-style auto filter. Skips temp,
                 fixture, cache, target, node_modules, vendor,
                 __pycache__ and similar build/dependency/noise
                 directories, keeps the top code extensions plus
                 recognised source extensions, and drops bulk binary
                 assets. An explicit -is replaces the extension part.
  --source       Auto-isolate the dominant source-code extension in the
                 repository by tokei line share, excluding .txt and .md.
                 Behaves like -is '*.EXT' for the detected extension.
  -is, --isolate PATTERN
                 Show only entries whose name matches PATTERN, e.g.
                 -is '*.md' (quote it), -is .md, or -is md, plus the
                 folders leading to them. Repeat to isolate several
                 types, or pass a comma list: -is '*.md,*.py'.
                 Matching is case-insensitive. '-is bin' isolates
                 binaries: exe/dll/so/dylib/bin plus extensionless
                 executable files (Linux/macOS).
  -mf, --match-file NAME [SECONDS [DEPTH]]
                 Show only files named NAME or NAME.<ext>
                 (case-sensitive stem, -mf README finds README.md),
                 modified within SECONDS (0 or omitted = any age),
                 searching DEPTH levels down (0 or omitted = current
                 directory only), plus the folders leading to them:
                 dsa -mf README.md 30 2; glob NAMEs match as patterns:
                 dsa -mf '*1f767*' 0 3. The search depth also sets
                 the display depth unless -l caps it. Combines with
                 -c, -i, -j, -is, -af, --lines and exclusions.
  -mfd, --match-folder NAME [SECONDS [DEPTH]]
                 Same, for folders; a matched folder shows its
                 contents within the display depth.
  --out FILE     Write the view to FILE (plain, no color) and print one
                 receipt line: dsa: wrote <path> (<n> entries, <bytes> bytes).
                 Exit status reflects listing success.
  --version      Show the version.
  --index-vars-file FILE
                 Wrapper protocol: write $aN index assignments and the
                 count to FILE (works with --shell, default bash).
  --shell MODE   Shell syntax for --index-vars-file: bash or powershell.
  -h, --help     Show this help.
  --update       Update dsa from the latest release.
  map NAME       Apply a preset from dsa.map in the project root or the
                 dsa repo checkout (built-in map 0 is -bin --lines -d -c
                 -af -sum -xd archive,fixtures). Config lines look like:
                 map 1: -bin --lines -c -af -sum -xd "archive,fixtures" --source
  repo TARGET    Repository summary: latest-commit branch, main, repo
                 age, total commits, busiest day, 10 most recent
                 commits. TARGET defaults to the current directory;
                 OWNER/REPO or a github.com URL full-clones once into
                 temp/repo-view/ and fetches on reuse. Local targets
                 read refs as-is (no fetch).
  --             Treat subsequent arguments as literal paths.

Set NO_COLOR=1 for plain terminal output. JSON and redirected output
are plain automatically. File and folder colors come from
~/.config/powerpath-bash/colors.conf (file=green, folder=bold green).

"#,
    "dsa ",
    env!("CARGO_PKG_VERSION"),
    "\n"
);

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
    compact: bool,
    auto_filter: bool,
    depth_given: bool,
    isolate_patterns: Vec<IsolatePattern>,
    source: bool,
    match_specs: Vec<MatchSpec>,
    target: String,
    out_file: Option<String>,
    index_vars_file: Option<String>,
    index_shell: indexvars::Shell,
    bin_flag: bool,
    bin_scope: Option<BinScope>,
    summary: bool,
}

struct Entry {
    name: String,
    rel: String,
    path: PathBuf,
    is_dir: bool,
    is_file: bool,
    is_symlink: bool,
    is_binary: bool,
    normal: bool,
    bin_layer: bool,
}

pub(crate) fn bin_other_filters(opts: &Options) -> bool {
    opts.directories_only
        || !opts.isolate_patterns.is_empty()
        || opts.auto_filter
        || !opts.match_specs.is_empty()
        || !opts.excluded_file_regexes.is_empty()
        || !opts.excluded_dir_globs.is_empty()
        || !opts.excluded_dir_regexes.is_empty()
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
    entries: u64,
    indexed: Vec<String>,
    matches: &'a MatchIndex,
}

fn main() {
    let code = run();
    std::process::exit(code);
}

fn run() -> i32 {
    let mut args: Vec<std::ffi::OsString> = env::args_os().skip(1).collect();
    if args.first().and_then(|a| a.to_str()) == Some("repo") {
        let arg = args.get(1).map(|a| a.to_string_lossy().into_owned());
        return repo::run(arg.as_deref());
    }
    if args.first().and_then(|a| a.to_str()) == Some("map") {
        let map_arg = args.get(1).map(|a| a.to_string_lossy().into_owned());
        let Some(name) = map_arg else {
            eprintln!("dsa: map expects a preset name, e.g. map 0");
            return 2;
        };
        let load_at = |start: &Path| -> Result<Option<mapconfig::MapConfig>, String> {
            mapconfig::load_near(start)
        };
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut config = match load_at(&cwd) {
            Ok(Some(cfg)) => Some(cfg),
            Ok(None) => None,
            Err(err) => {
                eprintln!("dsa: map config: {}", err);
                return 2;
            }
        };
        if config.is_none() {
            for raw in args.iter().skip(2) {
                let s = raw.to_string_lossy();
                if s.starts_with('-') {
                    continue;
                }
                let p = env_path(raw);
                if !p.is_dir() {
                    continue;
                }
                match load_at(&p) {
                    Ok(Some(cfg)) => {
                        config = Some(cfg);
                        break;
                    }
                    Ok(None) => {}
                    Err(err) => {
                        eprintln!("dsa: map config: {}", err);
                        return 2;
                    }
                }
            }
        }
        if config.is_none() {
            match mapconfig::load_global() {
                Ok(cfg) => config = cfg,
                Err(err) => {
                    eprintln!("dsa: map config: {}", err);
                    return 2;
                }
            }
        }
        let config = config.unwrap_or_else(mapconfig::MapConfig::defaults);
        let Some(preset) = config.preset(&name).map(|v| v.to_vec()) else {
            eprintln!(
                "dsa: unknown map {} (available: {})",
                bash_quote(&name),
                config.available()
            );
            return 2;
        };
        let mut mapped: Vec<std::ffi::OsString> =
            preset.iter().map(std::ffi::OsString::from).collect();
        mapped.extend(args.into_iter().skip(2));
        args = mapped;
    }
    if args.len() == 1 && args[0] == "--update" {
        return update::run();
    }
    let mut opts = match parse_args(&args) {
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
            if let Some(spec) = remote::parse_github(&target_raw) {
                match remote::ensure_repo(&spec) {
                    Ok(cache_path) => match fs::canonicalize(&cache_path) {
                        Ok(p) => p,
                        Err(_) => {
                            eprintln!(
                                "dsa: cannot list directory {}",
                                bash_quote(&target_raw)
                            );
                            return 1;
                        }
                    },
                    Err(err) => {
                        eprintln!("dsa: {}", err);
                        return 1;
                    }
                }
            } else {
                eprintln!("dsa: cannot list directory {}", bash_quote(&target_raw));
                return 1;
            }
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

    if opts.source {
        if let Some(ext) = project::detect_source_ext(&canonical, opts.show_hidden) {
            filter::isolate_add(&mut opts.isolate_patterns, &format!("*.{}", ext));
        }
    }
    let matches = MatchIndex::collect(&canonical, &opts.match_specs);
    let match_depth_max = opts.match_specs.iter().map(|s| s.depth).max().unwrap_or(0);
    if !opts.depth_given && match_depth_max > opts.depth {
        opts.depth = match_depth_max;
    }
    if opts.bin_flag && !opts.depth_given && !opts.compact && !opts.directories_only {
        opts.depth = u32::MAX;
    }
    if opts.bin_flag {
        opts.bin_scope = project::detect_bin_scope(&canonical, opts.show_hidden);
    }
    if opts.compact {
        if opts.show_json {
            eprintln!("dsa: -c cannot combine with -j");
            return 2;
        }
        if opts.show_counts || !opts.sort_keys.is_empty() {
            eprintln!("dsa: -c is a clean tree, directories first; use --lines for line counts");
            return 2;
        }
    } else if opts.auto_filter && !opts.summary {
        eprintln!("dsa: -af only applies with -c");
        return 2;
    }

    let base = posix_display(&canonical);
    let colors = if opts.out_file.is_some() {
        Colors::plain()
    } else {
        Colors::for_stdout(opts.show_json)
    };
    if let Some(out_arg) = opts.out_file.clone() {
        let mut buffer: Vec<u8> = Vec::new();
        let (entries, indexed) =
            match render_listing(&opts, &colors, &canonical, &base, &matches, &mut buffer) {
                Ok(v) => v,
                Err(_) => return 1,
            };
        let out_path = env_path(OsStr::new(&out_arg));
        if let Err(err) = fs::write(&out_path, &buffer) {
            eprintln!(
                "dsa: cannot write {}: {}",
                bash_quote(&out_arg),
                err
            );
            return 1;
        }
        if let Some(ref idx_path) = opts.index_vars_file {
            let path = env_path(OsStr::new(idx_path));
            if let Err(err) = indexvars::write_file(&path, opts.index_shell, &indexed) {
                eprintln!(
                    "dsa: cannot write index variables {}: {}",
                    bash_quote(idx_path),
                    err
                );
                return 1;
            }
        }
        let mut stdout = io::stdout();
        if writeln!(
            stdout,
            "dsa: wrote {} ({} entries, {} bytes)",
            out_arg,
            entries,
            buffer.len()
        )
        .is_err()
        {
            return 1;
        }
        return 0;
    }

    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let (entries, indexed) =
        match render_listing(&opts, &colors, &canonical, &base, &matches, &mut out) {
            Ok(v) => v,
            Err(_) => return 1,
        };
    let _ = entries;
    if out.flush().is_err() {
        return 1;
    }
    if let Some(ref idx_path) = opts.index_vars_file {
        let path = env_path(OsStr::new(idx_path));
        if let Err(err) = indexvars::write_file(&path, opts.index_shell, &indexed) {
            eprintln!(
                "dsa: cannot write index variables {}: {}",
                bash_quote(idx_path),
                err
            );
            return 1;
        }
    }
    0
}

fn render_listing(
    opts: &Options,
    colors: &Colors,
    canonical: &Path,
    base: &str,
    matches: &MatchIndex,
    out: &mut dyn Write,
) -> io::Result<(u64, Vec<String>)> {
    let bin_only = opts.bin_flag && !bin_other_filters(opts);
    let normal_root_depth = if bin_only { None } else { Some(opts.depth) };
    let bin_root_depth = if opts.bin_flag { u32::MAX } else { 0 };
    if opts.compact {
        let root = root_name_of(canonical);
        let result = compact::render(opts, colors, canonical, &root, matches, out)?;
        if opts.summary {
            out.write_all(b"\n")?;
            summary::render(opts, canonical, matches, out)?;
        }
        Ok((result.entries, result.indexed))
    } else if opts.show_json {
        let mut renderer = Renderer {
            opts,
            colors,
            base: base.to_string(),
            index_count: 0,
            entries: 0,
            indexed: Vec::new(),
            matches,
        };
        if opts.summary {
            let stats = summary::compute(opts, canonical, matches);
            out.write_all(b"{\"Summary\":")?;
            summary::write_json(&stats, out)?;
            out.write_all(b",\"Entries\":[")?;
            renderer.render_json_tree(canonical, "", normal_root_depth, bin_root_depth, out)?;
            out.write_all(b"]}\n")?;
        } else {
            out.write_all(b"[")?;
            renderer.render_json_tree(canonical, "", normal_root_depth, bin_root_depth, out)?;
            out.write_all(b"]\n")?;
        }
        Ok((renderer.entries, renderer.indexed))
    } else {
        let mut renderer = Renderer {
            opts,
            colors,
            base: base.to_string(),
            index_count: 0,
            entries: 0,
            indexed: Vec::new(),
            matches,
        };
        let root = renderer.root_name(canonical);
        write!(
            out,
            "\n{}{}{}{}/{}\n",
            colors.folder,
            display_name(&root),
            colors.reset,
            colors.gray,
            colors.reset
        )?;
        renderer.render_text_tree(
            canonical,
            "",
            "",
            normal_root_depth,
            bin_root_depth,
            out,
        )?;
        if opts.depth == 0 {
            out.write_all(b"\n")?;
        }
        if opts.summary {
            if opts.depth != 0 {
                out.write_all(b"\n")?;
            }
            summary::render(opts, canonical, matches, out)?;
        }
        Ok((renderer.entries, renderer.indexed))
    }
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
        compact: false,
        auto_filter: false,
        depth_given: false,
        isolate_patterns: Vec::new(),
        source: false,
        match_specs: Vec::new(),
        target: ".".to_string(),
        out_file: None,
        index_vars_file: None,
        index_shell: indexvars::Shell::Bash,
        bin_flag: false,
        bin_scope: None,
        summary: false,
    };
    let mut have_target = false;
    let mut literal = false;
    let mut i = 0usize;
    while i < args.len() {
        let current = args[i].to_string_lossy().into_owned();
        if !literal {
            if let Some((name, val)) = current.split_once('=') {
                if matches!(name, "--out" | "--index-vars-file" | "--shell") {
                    let value = val.to_string();
                    i += 1;
                    if value.is_empty() {
                        match name {
                            "--out" => eprintln!("dsa: --out expects a file path"),
                            "--index-vars-file" => {
                                eprintln!("dsa: --index-vars-file expects a file path")
                            }
                            _ => eprintln!("dsa: --shell expects bash or powershell"),
                        }
                        return Err(2);
                    }
                    match name {
                        "--out" => opts.out_file = Some(value),
                        "--index-vars-file" => opts.index_vars_file = Some(value),
                        _ => match ascii_lower(&value).as_str() {
                            "bash" => opts.index_shell = indexvars::Shell::Bash,
                            "powershell" => opts.index_shell = indexvars::Shell::PowerShell,
                            _ => {
                                eprintln!("dsa: --shell expects bash or powershell");
                                return Err(2);
                            }
                        },
                    }
                    continue;
                }
            }
            match current.as_str() {
                "-h" | "--help" => {
                    print!("{}", HELP);
                    return Err(0);
                }
                "-V" | "--version" => {
                    println!("dsa {}", env!("CARGO_PKG_VERSION"));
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
                "-bin" | "--bin" | "--binaries" => {
                    opts.bin_flag = true;
                    i += 1;
                    continue;
                }
                "-sum" | "--sum" | "--summary" => {
                    opts.summary = true;
                    i += 1;
                    continue;
                }
                "-c" | "--compact" => {
                    opts.compact = true;
                    i += 1;
                    continue;
                }
                "-af" | "--auto-filter" => {
                    opts.auto_filter = true;
                    i += 1;
                    continue;
                }
                "--source" | "-source" => {
                    opts.source = true;
                    i += 1;
                    continue;
                }
                "-is" | "--isolate" => {
                    let raw = if i + 1 < args.len() {
                        args[i + 1].to_string_lossy().into_owned()
                    } else {
                        String::new()
                    };
                    if raw.is_empty() {
                        eprintln!("dsa: -is expects a pattern, e.g. -is '*.md'");
                        return Err(2);
                    }
                    if !raw.chars().any(|c| matches!(c, '*' | '?' | '['))
                        && raw.contains('.')
                    {
                        let ext = raw.rsplit('.').next().unwrap_or("");
                        let ext_lower = ascii_lower(ext);
                        let suffix = format!(".{}", ext_lower);
                        let raw_exists = Path::new(&raw).exists();
                        if raw_exists && i + 2 < args.len() {
                            let next_str = args[i + 2].to_string_lossy().into_owned();
                            if !next_str.is_empty()
                                && Path::new(&next_str).exists()
                                && ascii_lower(&next_str).ends_with(&suffix)
                            {
                                filter::isolate_add(
                                    &mut opts.isolate_patterns,
                                    &format!("*.{}", ext_lower),
                                );
                                i += 2;
                                while i < args.len() {
                                    let probe = args[i].to_string_lossy().into_owned();
                                    if !probe.is_empty()
                                        && Path::new(&probe).exists()
                                        && ascii_lower(&probe).ends_with(&suffix)
                                    {
                                        i += 1;
                                    } else {
                                        break;
                                    }
                                }
                                continue;
                            }
                        }
                    }
                    if !filter::isolate_add(&mut opts.isolate_patterns, &raw) {
                        eprintln!("dsa: -is expects a pattern, e.g. -is '*.md,*.py'");
                        return Err(2);
                    }
                    i += 2;
                    continue;
                }
                "-mf" | "--match-file" | "-mfd" | "--match-folder" => {
                    let canonical = if current == "-mfd" || current == "--match-folder" {
                        "-mfd"
                    } else {
                        "-mf"
                    };
                    let is_dir = canonical == "-mfd";
                    let name = if i + 1 < args.len() {
                        args[i + 1].to_string_lossy().into_owned()
                    } else {
                        String::new()
                    };
                    if name.is_empty() || name.contains('/') {
                        eprintln!(
                            "dsa: {} expects an exact name, e.g. dsa {} README.md 30 2",
                            canonical, canonical
                        );
                        return Err(2);
                    }
                    i += 2;
                    let mut seconds = 0u64;
                    let mut depth = 0u32;
                    if i < args.len() {
                        let s = args[i].to_string_lossy().into_owned();
                        if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
                            seconds = s.parse::<u64>().unwrap_or(u64::MAX);
                            i += 1;
                            if i < args.len() {
                                let d = args[i].to_string_lossy().into_owned();
                                if !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()) {
                                    depth = d.parse::<u32>().unwrap_or(u32::MAX);
                                    i += 1;
                                }
                            }
                        }
                    }
                    opts.match_specs.push(MatchSpec {
                        is_dir,
                        name,
                        seconds,
                        depth,
                    });
                    continue;
                }
                "--out" | "--index-vars-file" | "--shell" => {
                    let flag = current.clone();
                    let value = if i + 1 < args.len() {
                        let v = args[i + 1].to_string_lossy().into_owned();
                        i += 2;
                        v
                    } else {
                        i += 1;
                        String::new()
                    };
                    if value.is_empty() {
                        match flag.as_str() {
                            "--out" => eprintln!("dsa: --out expects a file path"),
                            "--index-vars-file" => {
                                eprintln!("dsa: --index-vars-file expects a file path")
                            }
                            _ => eprintln!("dsa: --shell expects bash or powershell"),
                        }
                        return Err(2);
                    }
                    match flag.as_str() {
                        "--out" => opts.out_file = Some(value),
                        "--index-vars-file" => opts.index_vars_file = Some(value),
                        _ => match ascii_lower(&value).as_str() {
                            "bash" => opts.index_shell = indexvars::Shell::Bash,
                            "powershell" => opts.index_shell = indexvars::Shell::PowerShell,
                            _ => {
                                eprintln!("dsa: --shell expects bash or powershell");
                                return Err(2);
                            }
                        },
                    }
                    continue;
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
                    opts.depth_given = true;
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
                    let items: Vec<&str> = pattern
                        .split(',')
                        .map(|part| part.trim_matches(|c| c == ' ' || c == '\t'))
                        .filter(|part| !part.is_empty())
                        .collect();
                    if items.is_empty() {
                        eprintln!("dsa: {} expects an exclusion pattern", canonical_flag);
                        return Err(2);
                    }
                    for item in items {
                        if canonical_flag == "-xd" {
                            opts.excluded_dir_globs.push(GlobMatcher::new(item));
                        } else {
                            match RegexBuilder::new(item)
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
                                        bash_quote(item)
                                    );
                                    return Err(2);
                                }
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

fn root_name_of(canonical: &Path) -> String {
    let s = posix_display(canonical);
    let trimmed = s.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or("").to_string()
}

impl<'a> Renderer<'a> {
    fn root_name(&self, canonical: &Path) -> String {
        root_name_of(canonical)
    }

    fn render_text_tree(
        &mut self,
        dir: &Path,
        rel_prefix: &str,
        indent: &str,
        normal_depth: Option<u32>,
        bin_depth: u32,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let level = build_level(self.opts, self.matches, dir, rel_prefix, normal_depth, bin_depth);
        let total = level.entries.len();
        for (row, &idx) in level.order.iter().enumerate() {
            let entry = &level.entries[idx];
            let measurement = level.measurements[idx];
            let is_last = row + 1 == total;
            let prefix = if is_last { "╰── " } else { "├── " };
            let continuation = if is_last { "    " } else { "│   " };
            let normal_descend = entry.is_dir
                && !entry.is_symlink
                && entry.normal
                && normal_depth.map(|d| d > 0).unwrap_or(false);
            let bin_descend = entry.is_dir
                && !entry.is_symlink
                && entry.bin_layer
                && bin_depth > 0;
            let descend = normal_descend || bin_descend;
            let has_depth_slash = entry.is_dir
                && (normal_depth.unwrap_or(0) > 0 || descend);
            let label = if self.opts.show_index {
                self.index_count += 1;
                self.indexed
                    .push(join_posix(&self.base, &entry.rel));
                format!("[{}] ", self.index_count)
            } else {
                String::new()
            };
            let entry_color: &str = if entry.is_binary {
                self.colors.bold_yellow
            } else if entry.is_dir {
                self.colors.folder.as_str()
            } else {
                self.colors.file.as_str()
            };
            let shown_name = display_name(&entry.name);
            let mut suffix = String::new();
            if has_depth_slash {
                suffix.push('/');
            }
            let mut metrics_label = String::new();
            if self.opts.show_counts && entry.is_dir {
                let (file_count, dir_count) = count_children(self.opts, &entry.path);
                metrics_label.push_str(&format!(" [{}/{} | F/D]", file_count, dir_count));
            }
            if self.opts.show_size || (self.opts.bin_flag && entry.is_binary) {
                let bytes = measurement.map(|(b, _)| b);
                metrics_label.push(' ');
                metrics_label.push_str(&metrics::format_size(bytes));
            }
            if self.opts.show_lines
                && (!entry.is_dir || self.opts.directories_only)
                && !(self.opts.bin_flag && entry.is_binary)
            {
                match measurement.map(|(_, l)| l) {
                    Some(n) if n > 0 => metrics_label.push_str(&format!(" L{}", n)),
                    Some(_) => {}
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
                let metrics_color = if entry.is_binary {
                    self.colors.bold_yellow
                } else {
                    self.colors.gray
                };
                write!(
                    out,
                    "{}{}{}{}",
                    metrics_color,
                    suffix,
                    metrics_label,
                    self.colors.reset
                )?;
            }
            write!(out, "\n")?;
            self.entries += 1;
            if descend {
                let child_indent = format!("{}{}", indent, continuation);
                let child_normal = if normal_descend {
                    normal_depth.map(|d| d - 1)
                } else {
                    None
                };
                let child_bin = if bin_descend {
                    bin_depth.saturating_sub(1)
                } else {
                    0
                };
                self.render_text_tree(
                    &entry.path,
                    &entry.rel,
                    &child_indent,
                    child_normal,
                    child_bin,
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
        normal_depth: Option<u32>,
        bin_depth: u32,
        out: &mut dyn Write,
    ) -> io::Result<()> {
        let level = build_level(self.opts, self.matches, dir, rel_prefix, normal_depth, bin_depth);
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
                self.indexed
                    .push(join_posix(&self.base, &entry.rel));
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
            if self.opts.show_lines
                && (!entry.is_dir || self.opts.directories_only)
                && !(self.opts.bin_flag && entry.is_binary)
            {
                match measurement.map(|(_, l)| l) {
                    Some(n) => write!(out, ",\"Lines\":{}", n)?,
                    None => out.write_all(b",\"Lines\":null")?,
                }
            }
            let normal_descend = entry.is_dir
                && !entry.is_symlink
                && entry.normal
                && normal_depth.map(|d| d > 0).unwrap_or(false);
            let bin_descend = entry.is_dir
                && !entry.is_symlink
                && entry.bin_layer
                && bin_depth > 0;
            let descend = normal_descend || bin_descend;
            if descend {
                out.write_all(b",\"Children\":[")?;
                let child_normal = if normal_descend {
                    normal_depth.map(|d| d - 1)
                } else {
                    None
                };
                let child_bin = if bin_descend {
                    bin_depth.saturating_sub(1)
                } else {
                    0
                };
                self.render_json_tree(&entry.path, &entry.rel, child_normal, child_bin, out)?;
                out.write_all(b"]")?;
            }
            out.write_all(b"}")?;
            self.entries += 1;
        }
        Ok(())
    }
}

fn build_level(
    opts: &Options,
    matches: &MatchIndex,
    dir: &Path,
    rel_prefix: &str,
    normal_depth: Option<u32>,
    bin_depth: u32,
) -> Level {
    let mut entries = if let Some(nd) = normal_depth {
        collect_entries_normal(opts, matches, dir, rel_prefix, nd)
    } else {
        Vec::new()
    };
    if opts.bin_flag {
        let bins = collect_bin_entries(opts, dir, rel_prefix, bin_depth);
        if entries.is_empty() {
            entries = bins;
        } else {
            let mut index: HashMap<String, usize> = entries
                .iter()
                .enumerate()
                .map(|(i, e)| (e.rel.clone(), i))
                .collect();
            for bin in bins {
                if let Some(&i) = index.get(&bin.rel) {
                    entries[i].normal |= bin.normal;
                    entries[i].bin_layer |= bin.bin_layer;
                    entries[i].is_binary |= bin.is_binary;
                } else {
                    index.insert(bin.rel.clone(), entries.len());
                    entries.push(bin);
                }
            }
        }
    }
    if entries.len() > 1 {
        entries.sort_by(|a, b| fold_cmp(&a.name, &b.name));
    }
    let n = entries.len();
    let mut measurements: Vec<Option<(u64, u64)>> = vec![None; n];
    if opts.show_size || opts.show_lines || opts.sort_size || opts.bin_flag {
        let want_bytes = opts.show_size || opts.sort_size;
        let want_lines = opts.show_lines;
        for (idx, entry) in entries.iter().enumerate() {
            let entry_want_bytes = want_bytes || (opts.bin_flag && entry.is_binary);
            let entry_want_lines = want_lines
                && (!entry.is_dir || opts.directories_only)
                && !(opts.bin_flag && entry.is_binary);
            if !entry_want_bytes && !entry_want_lines {
                continue;
            }
            measurements[idx] = if opts.bin_flag {
                metrics::measure_skip_binaries(&entry.path, entry_want_bytes, entry_want_lines)
            } else {
                metrics::measure(&entry.path, entry_want_bytes, entry_want_lines)
            };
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

fn collect_entries_normal(
    opts: &Options,
    matches: &MatchIndex,
    dir: &Path,
    rel_prefix: &str,
    remaining_depth: u32,
) -> Vec<Entry> {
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
        if opts.bin_flag && bin_path_skipped(&rel) {
            continue;
        }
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
            if !matches.visible(&rel) {
                continue;
            }
            if !opts.isolate_patterns.is_empty()
                && !isolate_match(&opts.isolate_patterns, &name, Some(&path))
            {
                if is_symlink
                    || !isolate_has_match(opts, matches, &path, &rel, remaining_depth)
                {
                    continue;
                }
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
            if !matches.visible(&rel) {
                continue;
            }
            if !opts.isolate_patterns.is_empty()
                && !isolate_match(&opts.isolate_patterns, &name, Some(&path))
            {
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
            is_binary: false,
            normal: true,
            bin_layer: false,
        });
    }
    entries
}

fn collect_bin_entries(
    opts: &Options,
    dir: &Path,
    rel_prefix: &str,
    bin_depth: u32,
) -> Vec<Entry> {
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
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel_prefix, name)
        };
        if bin_path_skipped(&rel) {
            continue;
        }
        if !project::path_in_scope(opts.bin_scope.as_ref(), &rel) {
            continue;
        }
        let is_symlink = fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        let meta = fs::metadata(&path).ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let is_file = meta.as_ref().map(|m| m.is_file()).unwrap_or(false);
        if is_dir {
            if bin_depth > 0 && bin_has_match(opts, &path, &rel, bin_depth) {
                entries.push(Entry {
                    name,
                    rel,
                    path,
                    is_dir,
                    is_file,
                    is_symlink,
                    is_binary: false,
                    normal: false,
                    bin_layer: true,
                });
            }
        } else if (is_file || is_symlink)
            && project::file_in_scope(opts.bin_scope.as_ref(), &rel)
            && strict_bin_match(&name, Some(&path))
        {
            entries.push(Entry {
                name,
                rel,
                path,
                is_dir,
                is_file,
                is_symlink,
                is_binary: true,
                normal: false,
                bin_layer: true,
            });
        }
    }
    entries
}

fn bin_has_match(opts: &Options, dir: &Path, rel_prefix: &str, depth: u32) -> bool {
    if depth == 0 {
        return false;
    }
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return false,
    };
    for item in rd.flatten() {
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        if !opts.show_hidden && name.starts_with('.') {
            continue;
        }
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel_prefix, name)
        };
        if bin_path_skipped(&rel) {
            continue;
        }
        if !project::path_in_scope(opts.bin_scope.as_ref(), &rel) {
            continue;
        }
        let ft = match item.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if ft.is_dir() {
            if bin_has_match(opts, &path, &rel, depth - 1) {
                return true;
            }
        } else if (ft.is_file() || ft.is_symlink())
            && project::file_in_scope(opts.bin_scope.as_ref(), &rel)
            && strict_bin_match(&name, Some(&path))
        {
            return true;
        }
    }
    false
}

fn isolate_has_match(
    opts: &Options,
    matches: &MatchIndex,
    dir: &Path,
    rel_prefix: &str,
    depth: u32,
) -> bool {
    if depth == 0 {
        return false;
    }
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return false,
    };
    for item in rd.flatten() {
        let path = item.path();
        let name = item.file_name().to_string_lossy().into_owned();
        if !opts.show_hidden && name.starts_with('.') {
            continue;
        }
        let rel = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", rel_prefix, name)
        };
        if opts.bin_flag && bin_path_skipped(&rel) {
            continue;
        }
        let is_symlink = fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        let meta = fs::metadata(&path).ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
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
            if isolate_match(&opts.isolate_patterns, &name, Some(&path))
                && matches.visible(&rel)
            {
                return true;
            }
            if !is_symlink && isolate_has_match(opts, matches, &path, &rel, depth - 1) {
                return true;
            }
        } else {
            if opts.directories_only {
                continue;
            }
            if opts
                .excluded_file_regexes
                .iter()
                .any(|r| r.is_match(&name))
            {
                continue;
            }
            if isolate_match(&opts.isolate_patterns, &name, Some(&path))
                && matches.visible(&rel)
            {
                return true;
            }
        }
    }
    false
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
            compact: false,
            auto_filter: false,
            depth_given: false,
            isolate_patterns: Vec::new(),
            source: false,
            match_specs: Vec::new(),
            target: ".".to_string(),
            out_file: None,
            index_vars_file: None,
            index_shell: indexvars::Shell::Bash,
            bin_flag: false,
            bin_scope: None,
            summary: false,
        };
        let colors = Colors {
            file: "\x1b[31m".to_string(),
            folder: "\x1b[1;34m".to_string(),
            gray: "\x1b[90m",
            bold_white: "\x1b[1;37m",
            bold_yellow: "\x1b[1;33m",
            reset: "\x1b[0m",
            enabled: true,
        };
        let mut renderer = Renderer {
            opts: &opts,
            colors: &colors,
            base: dir.to_string_lossy().replace('\\', "/"),
            index_count: 0,
            entries: 0,
            indexed: Vec::new(),
            matches: &MatchIndex::empty(),
        };
        let mut out: Vec<u8> = Vec::new();
        renderer
            .render_text_tree(&dir, "", "", Some(1), 0, &mut out)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1b[31ma.txt\x1b[0m"));
        assert!(text.contains("\x1b[1;34msub\x1b[0m\x1b[90m/\x1b[0m"));
        assert!(text.contains("[1] "));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn colored_tree_binary_is_bold_yellow_and_bypasses_filters() {
        let dir = temp_dir("bin-tree-color");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("target/debug")).unwrap();
        fs::write(dir.join("src/main.rs"), b"fn main() {}\n").unwrap();
        fs::write(dir.join("target/debug/app.exe"), b"MZ\x90\x00").unwrap();
        let args: Vec<std::ffi::OsString> = ["-bin", "-is", "*.rs"]
            .iter()
            .map(|s| std::ffi::OsString::from(*s))
            .collect();
        let mut opts = parse_args(&args).unwrap();
        opts.depth = 4;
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
        let mut renderer = Renderer {
            opts: &opts,
            colors: &colors,
            base: dir.to_string_lossy().replace('\\', "/"),
            index_count: 0,
            entries: 0,
            indexed: Vec::new(),
            matches: &matches,
        };
        let mut out: Vec<u8> = Vec::new();
        renderer
            .render_text_tree(&dir, "", "", Some(opts.depth), opts.depth, &mut out)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("\x1b[1;33mapp.exe\x1b[0m"), "binary label: {}", text);
        assert!(text.contains("\x1b[1;33m 4 B\x1b[0m"), "binary size: {}", text);
        assert!(text.contains("\x1b[32mmain.rs\x1b[0m"), "source label: {}", text);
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
