<p align="center">
  <img src="assets/banner.png" alt="dsa — directory tree, numbered for action" width="100%">
</p>

<p align="center">
  <strong>The whole repo, one clean tree. Every entry numbered.</strong>
</p>

<p align="center">
  <code>dsa</code> shows the tree. <code>-i</code> numbers it.
  <code>$a3</code> is entry 3, in any command.
</p>

---

```bash
dsa                  # immediate entries
dsa -c               # compact whole-repo tree
dsa -c -i            # numbered — then rm "$a3", gev open $a3, ...
dsa map 0            # preset view: binaries, lines, summary
dsa repo .           # repo age, stars, CI, recent commits, branches
dsa black-ether/repoo  # any GitHub repo, cloned once and listed
```

![Compact tree with line counts and built binaries highlighted](assets/dsa-compact-tree.webp)

`dsa` is a fast directory-tree renderer distributed as a single Rust
binary plus thin shell wrappers. The binary owns all traversal, filtering,
sorting, metrics and rendering; the Bash and PowerShell wrappers only
manage the shared `$aN` index variables for `-i`. It is the tree tool of
the PowerPath family, next to `asd` (navigates) and `pp` (remembers).

See `blueprint/DSA-BINARY-PLAN.md` for the architecture and behaviour
contract, and `docs/agent-reference.md` for the agent-facing workflow.

## Install

Releases are published on GitHub Releases with one asset per platform
(`dsa-<version>-x86_64-pc-windows-msvc.zip`,
`dsa-<version>-x86_64-unknown-linux-gnu.tar.gz`,
`dsa-<version>-aarch64-apple-darwin.tar.gz`,
`dsa-<version>-x86_64-apple-darwin.tar.gz`), each containing the binary,
`dsa.bash`, `dsa.ps1`, this README and `LICENSE`, plus a
`SHA256SUMS` asset covering all archives.

### Unix (Linux/macOS)

```bash
curl -fsSL https://raw.githubusercontent.com/black-ether/dsa/main/bootstrap.sh | bash
# add ~/.local/bin to PATH, then in interactive Bash:
source ~/.local/bin/dsa.bash
```

`bootstrap.sh` installs to `$HOME/.local/bin` by default
(`DSA_INSTALL_DIR` overrides it). For a local archive, set
`DSA_ARCHIVE=/path/to/archive.tar.gz`; set `DSA_VERSION` to pin a
release version.

### Windows

```powershell
irm https://raw.githubusercontent.com/black-ether/dsa/main/bootstrap.ps1 | iex
# add %LOCALAPPDATA%\dsa\bin to PATH, then in PowerShell:
. "$env:LOCALAPPDATA\dsa\bin\dsa.ps1"
```

`bootstrap.ps1` installs to `%LOCALAPPDATA%\dsa\bin` by default
(`-InstallDir` overrides it; `-ArchivePath` installs from a local zip).
Both bootstraps install `dsa`, `dsa.bash`, `dsa.ps1`, `README.md` and `LICENSE`
into the chosen directory.

## Usage

![dsa inside gevh — compact tree, map preset, and repo view in three panes](assets/dsa-in-action.webp)

Taken inside [gevh](https://github.com/black-ether/gevh), the terminal
workspace for agent sessions: `dsa` in a Bash pane (top left), `dsa map 0`
in cmd (bottom left), and `dsa repo .` in PowerShell (right) — one binary,
every shell, same tree.

```bash
dsa                       # immediate entries
dsa -l 2                  # two levels
dsa -c                    # compact whole-repo tree
dsa -c -af                # compact with auto filter
dsa map 0                 # preset map from dsa repo or project dsa.map
dsa map 1                 # uses map 1 from dsa.map (with --source)
dsa --source              # auto-isolate the repo's dominant source extension
dsa -c -s                 # compact with recursive sizes
dsa -d --lines            # recursive line totals for each directory
dsa -bin                  # built binaries (project-aware) with sizes
dsa -sum                  # production/tests/docs/comments line summary
dsa -i -l 1               # numbered entries and shell $aN variables
dsa --out view.txt -c     # write view to a file, print a receipt
dsa black-ether/repoo     # list a GitHub repo (cloned once into temp/)
dsa -c -s black-ether/repoo
dsa repo                  # one-screen repo summary (branch, age, stars,
                          # commits, releases, latest CI, branch tree)
dsa repo black-ether/dsa  # same, for a GitHub repo or a local path
dsa --version
dsa --update
```

Every short flag has a long alias (`--compact`, `--auto-filter`,
`--sizes`, `--lines`, `--index`, `--depth`, ...); see `dsa --help`.
A target that is not a local directory but looks like a GitHub repository
(`owner/repo` or a `github.com` URL) is shallow-cloned once into `temp/`
under the dsa repo (override with `DSA_REPO`) and then behaves exactly
like a local path for every flag; later runs reuse the existing clone.
`--update` checks the latest GitHub release and replaces the binary in
place (on Windows the replacement finishes just after the process exits).

The Bash wrapper is sourced as a function (`source dsa.bash`); the
PowerShell wrapper is dot-sourced (`'. .\dsa.ps1'`). Both look for the
binary beside the wrapper first, then on `PATH`, and fail with a clear
error instead of falling back to any shell implementation. `-i` writes
index variables through a temporary file (`--index-vars-file` /
`--shell`), updates `$a1`, `$a2`, ... and unsets stale tail variables
after a shorter or empty listing. Other invocations leave `$aN` alone.

Map presets live in `dsa.map` (or hidden `.dsa-map`) in the dsa repo
root, so they work from any directory; a local project `dsa.map` overrides it:
one `map NAME: ARGS` line each, e.g.
`map 1: -bin --lines -c -af -sum -xd "archive,fixtures" --source`.
`--source` auto-isolates the dominant source extension by tokei line
share (ignoring `.txt` and `.md`), like `-is "*.rs"` on a Rust repo.
Without a config file, `map 0` uses `-bin --lines -d -c -af -sum -xd archive,fixtures`.

The sourced wrappers also define `dsaup`, which runs
`cargo build --release` in the local `dsa` checkout and copies the fresh
binary over the installed one (saving the previous binary as `.bak`).
Set `DSA_REPO` or `DSA_INSTALL_DIR` to override the checkout/install paths.

Colours come from `~/.config/powerpath-bash/colors.conf`; `NO_COLOR=1`
disables them. JSON, redirected output and `--out` files are plain.

## What you can build with it

`dsa repo` output is plain, structured text an agent can lift straight
into something visual. This dashboard of two repos — age, commits, busiest
day, stars, release, latest CI, recent commits — was built from it:

[![gev and gevh dashboard built from dsa repo output](assets/dsa-dashboard.webp)](https://muse.ai/s/gev-and-gevh-dashboard-xcxv7nxrxyxqx0xtxlxc/bAZUPbsxZ9B3k7IoQ_eeAhJa1FXTZlNp4HeOjWK1LKg)

Open the live dashboard:
[gev and gevh dashboard](https://muse.ai/s/gev-and-gevh-dashboard-xcxv7nxrxyxqx0xtxlxc/bAZUPbsxZ9B3k7IoQ_eeAhJa1FXTZlNp4HeOjWK1LKg).

## Development

```bash
cargo test --offline
bash tests/golden/regenerate.sh   # regenerate S0/S1/S2 expectations from Bash reference
cargo build --release --offline
bash scripts/package-release.sh x86_64-unknown-linux-gnu
```

The golden suite lives in `tests/golden/`; see `tests/golden/README.md`.
