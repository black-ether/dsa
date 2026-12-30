# dsa — agent reference

`dsa` renders directory trees deterministically. Prefer the long flag
names in transcripts: they are self-documenting and avoid invented
short-flag combinations.

## Generating a view for Jo

Generate the view with `dsa` and write it to a file; show Jo the file
path (and the one-line receipt), and do **not** paste the tree into the
conversation context just to relay it.

```bash
dsa --compact --auto-filter --out .dsa-view.txt ./project
# stdout: dsa: wrote .dsa-view.txt (42 entries, 1837 bytes)
```

- `--out FILE` writes the view plain (no colour) to `FILE` and prints
  one receipt line to stdout:
  `dsa: wrote <path> (<n> entries, <bytes> bytes)`.
- `<n> entries` counts entries in the generated view: rows for a tree,
  objects for JSON, and visible directory rows plus grid cells for
  compact output (a collapsed run is one cell; folded tests are folded
  into their subject).
- `<bytes>` is the exact file size of `FILE`.
- Exit status reflects listing success; listing errors and write errors
  are reported on stderr and exit non-zero.
- Read the file only when you need details; show Jo the path first.

Useful long forms:

```bash
dsa --compact --sizes               # -c -s: gray recursive size suffixes
dsa --compact --sizes --lines       # -c -s --lines: both suffixes
dsa --compact --auto-filter         # -c -af
dsa --isolate '*.md'                # -is
dsa --match-file README.md 30 2     # -mf NAME [SECONDS [DEPTH]]
dsa --match-folder docs             # -mfd
dsa --exclude-file '\.log$' --exclude-dir 'node_modules' --exclude-dir-regex '^cache-[0-9]+$'
dsa --sort df,nd                    # -sp
dsa --json --index --folder-counts --depth 2
dsa --all --dirs-only --sizes --lines
dsa -bin                           # binaries with sizes and containing folders
dsa --summary                      # production/tests/docs/comments percentages
dsa map 0                          # preset from dsa repo dsa.map or project dsa.map
dsa --source                       # auto-isolate dominant source extension
dsa -c -s black-ether/repoo        # GitHub owner/repo, cloned once into temp/
```

Notes:

- `--compact` rejects `--json`, `--folder-counts` and `--sort`; `-s` and
  `--lines` are supported in compact mode. Sizes use whole units
  (`800 B`, `1 KB`) matching non-compact `--sizes`; folder sizes are
  recursive. Lines are newline counts like `wc -l`; counts over 3000 are
  bold white in compact mode. With `--dirs-only`, `--lines` on
  directories shows the recursive total newline count of all regular
  files they contain (hidden files inside the directory count; symlinks
  inside directories are not followed).
- `-bin` / `--bin` lists built binary files and the folders that
  contain them, with sizes on the binary files, in bold yellow when
  colour is enabled. Alone it shows only binaries; combined with
  filters (`--isolate`, `--auto-filter`, `--match-file`/`--match-folder`,
  exclusions) or `--dirs-only` the binaries bypass those filters and are
  added to the filtered view, with size still shown alongside
  `--lines`/`--sizes`. `-l`/`--depth` never hides binaries: `-bin`
  ignores the depth limit and always searches all depths.
  Detection uses executable/shared-library extensions and magic bytes
  (ELF, Mach-O, PE, WebAssembly) on Linux, macOS and Windows. The project
  type is chosen by the dominant tokei language line share: Rust searches
  `target/release` only (not `target/debug`), Go searches `bin`/`dist`/
  `build`, C/C++ search `build`/`bin`/`dist`/`out`, Zig searches
  `zig-out/bin`, and other known layouts are hardcoded per language;
  unrecognised project types fall back to scanning the tree. Build-cache
  intermediates are skipped: Cargo `target` `build`/`deps`/`incremental`
  dirs, `__pycache__`/`.pyc`, `.rlib`/`.pdb`, `node_modules`, `.git`.
  If nothing has been built in the detected output dirs, nothing is
  listed. It searches all depths unless `--depth` caps it; `-d` shows
  only the folders containing binaries; add `--sizes` for recursive
  folder sizes too. With `--lines`, binary files (and build cache
  artifacts) are excluded from line counts; binary rows show only
  their size.
- `-sum` / `--summary` appends a bare two-line summary (categories
  with percentages, then total) to the view, with percentages of total
  counted lines (tokei-
  supported files; docs paths/extensions count as docs (when `--auto-filter`
  is active, `-sum` still includes docs but only `.md` and `.txt` files),
  test paths and names (including `_tests`/`tests.rs`/`_test` variants and
  inline Rust `#[cfg(test)] mod ... { ... }` / `mod ...;` items) count as
  tests, comment lines in code as comments, and remaining non-comment lines
  including blanks as production/tests). It respects
  the listing filters (`--all`, `--isolate`, `--exclude-*`,
  `--match-file`/`--match-folder`, `--auto-filter`, including with
  `--compact`); display-only flags (`--dirs-only`, `--depth`, `--index`,
  `--folder-counts`, `--sizes`, `--lines`, `--sort`) still shape the tree
  shown before the summary but do not change the repo totals themselves.
  With `--json`, the output is a JSON object with `Summary` and `Entries`.
  It respects tokei's `.gitignore`/hidden defaults unless `--all` is
  given; `.git` is always skipped.
- `--auto-filter` applies only with `--compact`; an explicit `--isolate`
  replaces the auto-filter extension selection.
- `--source` auto-isolates the dominant source extension by tokei line
  share, excluding `.txt` and `.md`; it behaves like `-is "*.EXT"`.
- A target that is not a local directory but parses as GitHub
  `owner/repo` or a `github.com` URL is shallow-cloned once into
  `temp/<owner>/<repo>` under the dsa repo (`DSA_REPO` overrides the
  repo root) and then listed as a local directory; later runs reuse the
  cached clone and all flags/combos work unchanged.
- `dsa map NAME` expands a preset from `dsa.map` (or `.dsa-map`) found in
  the project root or the dsa repo checkout (`~/scripts/dsa/dsa.map`), so
  repo presets work from any directory; a project-local config overrides
  the repo one. Format is `map NAME: ARGS` per line (shell-style quoting
  is supported). Built-in `map 0` is
  `-bin --lines -d -c -af -sum -xd archive,fixtures` and is overridden
  when the config defines `map 0`.
- `--isolate bin` selects binaries (`exe`/`dll`/`so`/`dylib`/`bin` plus
  extensionless executables).
- `--match-file` / `--match-folder` names are exact or shell glob,
  case-sensitive; optional age is in seconds (`0` = any age), optional
  depth is levels below current directory (`0` = current directory only).
  Search depth sets display depth unless `--depth` caps it.
- Exclusions are case-insensitive and apply at every depth; regexes use
  Rust `regex` syntax. Folder counts and sizes are measured before
  exclusions.
- Colours: `~/.config/powerpath-bash/colors.conf` (`file=`, `folder=`),
  disabled by `NO_COLOR=1`, redirection, JSON or `TERM=dumb`. On Windows
  the console's virtual-terminal processing is enabled automatically so
  ANSI colours also work in legacy console windows.

## Numbered listings and wrappers

`dsa --index` numbers entries in display order and the thin shell
wrappers publish them as `$a1`, `$a2`, ... in the caller's shell:

```bash
dsa -i -l 1 ./project   # after sourcing wrappers/dsa.bash or wrappers/dsa.ps1
rm "$a3"
```

- Wrappers invoke the binary and preserve its stdout, stderr and exit
  code. They do not implement tree logic and have no Bash/PowerShell
  fallback.
- A shorter listing unsets leftover `$aN` variables; an empty listing
  clears all of them. Plain listings without `-i` leave `$aN` alone.
- Binary discovery looks beside the wrapper first, then on `PATH`; a
  missing binary is a clear stderr error with exit code 127.
- The wrappers also define `dsaup`: it builds `target/release` from the
  local checkout (`DSA_REPO`, default `~/scripts/dsa`) and installs the
  binary over `DSA_INSTALL_DIR` / the default install directory, keeping
  the previous binary as `.bak`.
- Wrapper protocol (internal): `--index-vars-file=FILE --shell=bash|powershell`
  writes the full new `$aN` set and `_asd_index_var_count` to `FILE`
  (even for an empty listing, with count 0); stdout stays the clean view.
  The wrapper sources and deletes the temp file and owns unsetting the
  stale tail.
