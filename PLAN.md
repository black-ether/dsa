# dsa as a single binary — implementation plan for Pi

Date: 2026-12-30. Author: Hana. Implementer: Pi (on Jo's Windows
machine). Evaluator: Hana, independently, per slice. Jo rules
merge/release; nothing publishes without Jo's word.

## 0. Goal, in Jo's words

Agents generate the pretty view for humans. The rendering must be
deterministic tool output — identical whoever invokes it, from any
shell — not model-improvised text. One implementation of the tree
logic; no Bash/Rust drift.

## 1. Architecture

**New Rust repository** (Jo, 2026-12-30): dsa becomes its own
product. The binary is the core; Bash/PowerShell (and any other
shell) wrappers live in the new repo beside it. Agents use the
binary to generate the human view. pp and asd stay in
powerpath-bash and are not expected to join; compatibility with
them is protocol-level only — shared `$aN` index variables,
shared `colors.conf`, shared listing conventions — not shared
code or releases. Golden fixtures (§4) are generated once from
Bash `dsa.bash` at powerpath-bash `7fa0b1a` and committed into
the new repo as the contract; after that the Bash original is
history, not a dependency.

- **Binary core** (`dsa` executable, Rust): all traversal, filtering,
  sorting, metrics, and rendering logic. The only implementation.
- **Thin shell wrappers** (Bash function + PowerShell function):
  session state only. They invoke the binary, display its output,
  and apply the index-variable assignments (`$a1`, `$a2`, …) the
  binary emits for `-i`. No tree logic in the wrapper.
- **Agent mode**: binary writes the view to a file and prints a
  one-line receipt (path, entry count, bytes), so the pretty view
  does not enter the agent's context just to be relayed to Jo.
  Same pattern as `pp task`: file + receipt, read only if needed.

Reference implementation for behaviour: current Bash `dsa.bash`
(1,627 lines) at powerpath-bash `7fa0b1a`. Where this plan and the
Bash behaviour disagree, Bash wins unless a slice says otherwise
(the one deliberate change is §5, `-s` in compact mode).

## 2. Non-goals

- No new listing features beyond §5. Parity first.
- asd/pp stay Bash. Only dsa gets a binary.
- No daemon, no config file format change: colors still come from
  `~/.config/powerpath-bash/colors.conf` (`file=`, `folder=`),
  `NO_COLOR=1` still disables, redirected/JSON output still plain.
- No auto-update mechanism in v1 beyond what §8 decides.

## 3. Behaviour contract (parity surface)

Everything in current `dsa --help`, specifically:

- Listing: `-a` dotfiles, `-d` dirs only, `-l LEVEL` depth
  (default 0 = immediate entries; compact default unlimited,
  `-l` caps with hidden-level summary), `-i` numbering in display
  order, `-j` JSON array (with `-i`, includes Index), `-f` folder
  counts `[files/dirs | F/D]`.
- Compact `-c`: directories first, single-child chain flattening
  (`metrics/src/main.rs`), column grid for files, run collapsing
  (`report-*.md x7`), test folding (`helper.go (+1 test)`), no
  header/counts/sizes unless `--lines` (or `-s`, §5). Git repo:
  file list from git (tracked + untracked, .gitignore respected);
  `-a` adds gitignored. Elsewhere plain walk. Dot-directories
  included. Collapsed runs/folded tests get no `-i` number.
  Rejects `-j`, `-f`, `-sp` (and today `-s`; §5 lifts that).
- `-af/--auto-filter` with `-c` only: noise-dir skipping, code
  extension keep-list, bulk-binary drop, footer stating the
  filter; explicit `-is` replaces the extension part.
- `-is PATTERN`: case-insensitive name match, `*.md`/`.md`/`md`
  equivalent, repeatable/comma list, ancestors shown; `-is bin`
  isolates binaries (exe/dll/so/dylib/bin + extensionless
  executable on Unix).
- `-mf/-mfd NAME [SECONDS [DEPTH]]`: exact/stem match
  (case-sensitive), glob NAME as pattern, age/depth semantics,
  search depth implies display depth unless `-l` caps; combines
  with `-c -i -j -is -af --lines` and exclusions.
- `-s` sizes (file + recursive folder), `--lines` newline counts
  `L<n>` (bold white over 3000 in compact), `-sp KEYS` sort keys
  (n/nd df/ff s/sd dm/dmd dc/dcd la/lad fp/fpd t/td; name asc
  breaks ties), exclusions `-xf/-xd/-xdr` (case-insensitive,
  every depth, excluded dirs pruned; folder counts/sizes measured
  before exclusions).
- Errors: exit 2 usage, exit 1 runtime, messages on stderr,
  wording preserved where users/agents may match on it.

## 4. Golden parity tests (slice 0, before any Rust)

Generate fixtures from the Bash implementation and commit them as
the contract:

1. Fixture trees: small repo with git (tracked/untracked/ignored),
   plain dir, deep chains, run-collapse names, test files,
   dot-dirs, unicode/CJK names, spaces, symlinks, empty dirs,
   `-is bin` shapes.
2. For each fixture × flag matrix (the §3 surface, sensible
   combinations), capture Bash stdout/stderr/exit code with
   `NO_COLOR=1`, fixed `COLUMNS`, `LC_ALL=C.UTF-8`.
3. The Rust binary must reproduce these byte-for-byte, except the
   §5 change and any Jo-approved deviation recorded in the slice
   report. Colour output tested separately with forced colour.

This is the acceptance backbone: Hana re-runs the golden suite
against the pinned binary revision, plus probes.

## 5. The one deliberate change: `-s` in compact mode

Jo hit `dsa -c -d -af -s` → rejected. Lift the rejection:
`-c -s` shows gray size suffixes like `--lines` does (recursive
for directories, human units matching non-compact `-s`).
`-c -s --lines` shows both. Update help text accordingly.
Golden fixtures for `-c -s` are new (no Bash reference); Hana
evaluates against this spec, Jo eyeballs the rendering.

## 6. Wrapper protocol

- Settled (Hana, 2026-12-30): `--index-vars-file=PATH`. Wrapper
  passes a temp file path; binary writes assignments there in
  the wrapper's shell syntax (`--shell=bash|powershell`); wrapper
  evals/dot-sources it, deletes it. Stdout stays the clean view.
  Rejected fd 3: PowerShell has no clean equivalent. The file is
  written even when the listing is empty (clear-all semantics).
- Stale-tail rule preserved: shorter listing unsets leftover
  `$aN`; empty listing clears all. Wrapper owns unsetting;
  binary emits the full new set + count.
- Wrapper must not alter exit code or stderr.
- Binary discovery: wrapper looks beside itself, then PATH;
  clear error if missing (no silent fallback to old Bash logic —
  that would reintroduce drift).

## 6b. Long flag names (agent-facing)

Short flags stay for humans; every flag also gets a long form,
same semantics, documented in help. Agents are instructed to use
the long forms: self-documenting in transcripts, no memorised
letter codes, far less chance of a model inventing `-af`-style
combinations wrong. Existing: `--compact`, `--auto-filter`,
`--lines`, `--help`, `--update`. New aliases:
`--all` (-a), `--dirs-only` (-d), `--depth` (-l), `--index` (-i),
`--json` (-j), `--folder-counts` (-f), `--sizes` (-s),
`--sort` (-sp), `--isolate` (-is), `--match-file` (-mf),
`--match-folder` (-mfd), `--exclude-file` (-xf),
`--exclude-dir` (-xd), `--exclude-dir-regex` (-xdr),
`--out` (agent mode, §7). Golden fixtures cover short forms;
long forms get equivalence tests (same output as short twin).

## 7. Agent mode

- `dsa --out FILE [flags] [PATH]`: writes the view (plain, no
  colour) to FILE, prints one receipt line to stdout:
  `dsa: wrote <path> (<n> entries, <bytes> bytes)`.
- Exit code reflects listing success, not file write alone.
- Documented in help + `docs/agent-reference.md` with the
  instruction agents should get: generate the view with dsa,
  show Jo the file, don't paste the tree into context.

## 8. Distribution (settled, Hana 2026-12-30)

GitHub Releases on black-ether/dsa: one asset per platform
(`dsa-<version>-x86_64-pc-windows-msvc.zip`,
`dsa-<version>-x86_64-unknown-linux-gnu.tar.gz`,
`dsa-<version>-aarch64-apple-darwin.tar.gz`,
`dsa-<version>-x86_64-apple-darwin.tar.gz`), each containing
binary + wrappers + README. `bootstrap.sh`/`bootstrap.ps1`
install to `~/.local/bin` (Unix) / `%LOCALAPPDATA%\dsa\bin`
(Windows). `--update` checks the latest release and replaces
the binary in place. Version in `--help` footer and `--version`.
No package managers (winget/brew/cargo install) in v1 — add
only if users ask. No release without Jo's word.

## 9. Slices and acceptance

Each slice: Pi implements on a branch, Jo says go, Hana evaluates
the exact pinned revision (golden suite + probes + Windows
evidence reviewed, not reproduced — no Windows host here), verdict
ACCEPT / NOT-YET, Jo rules merge.

1. **S0 Golden fixtures** (§4) from Bash. Accept: fixtures cover
   §3 matrix; regeneration script committed.
2. **S1 Core listing**: traversal, `-a -d -l -i -j -f -s --lines
   -sp`, exclusions, colours, errors. Accept: golden parity.
3. **S2 Compact**: `-c` all rules, `-af`, `-is`, `-mf/-mfd`,
   git file list. Accept: golden parity incl. gev-shaped tree.
4. **S3 `-s` in compact** (§5) + agent mode (§7). Accept: spec
   probes; Jo eyeballs rendering.
5. **S4 Wrappers + distribution** (§6, §8): Bash + PowerShell
   wrappers, `$aN` lifecycle, install/update path. Accept:
   wrapper probes on Linux/Git Bash evidence from Pi's machine;
   Jo live-tests on Windows.
6. **S5 Cutover**: Bash `dsa.bash` becomes wrapper-only, docs
   updated, old logic deleted. Only after S1–S4 ACCEPT and Jo's
   explicit word. Bash implementation stays in git history as
   the parity reference.

Performance bar: compact tree on a 10,000-file tree ≤ 0.5s
(codemap measured 0.46s; Bash after trim 2.4s). Startup
negligible. Memory bounded by entry count, no full-content reads
except `--lines` (existing 2 MiB cap preserved).

## 10. Settled decisions (Hana, 2026-12-30, Jo delegated)

- **Dependencies: two crates, no more.** `regex` (for -xf/-xdr)
  and `unicode-width` (grid alignment). Everything else std.
  Hand-rolling either is a parity bug farm; both crates are
  mature, small, and effectively standard.
- **Git file list: shell out to `git ls-files`** exactly as the
  Bash version relies on git. No gitignore reimplementation.
  If git is absent or the dir is not a repo: plain walk (same
  fallback as today).
- **Regex syntax: Rust `regex` crate syntax, documented.**
  Bash ERE and Rust regex agree on the common patterns users
  actually write (`\.log$`, `^cache-[0-9]+$`); where they
  differ, help text says "Rust regex syntax" and golden tests
  pin the common patterns. No translation layer.
- **Unicode width: `unicode-width` crate**, golden fixtures
  with CJK names pin the grid alignment.
- **Wrapper protocol: `--index-vars-file`** (§6).
- **Distribution: GitHub Releases + bootstrap** (§8).

## 11. Slice prompts for Pi (self-contained, one session, compact between)

Jo runs one Pi session, compacting after each slice. Each prompt
re-anchors Pi after compaction: plan path, base revision, scope,
stop condition. Paste one at a time; do not paste the next until
Hana's evaluation of the previous slice is ACCEPT (or Jo overrides).

### Prompt 1 — golden fixtures + core listing (S0+S1)

> Follow flowork. Implement slices S0+S1 of DSA-BINARY-PLAN.md (in Jo's workspace
> folder 2026-12-30-muse-plan-dsa-binary; Jo will give you the
> file). Repository: black-ether/dsa (created 2026-12-30, public, Apache-2.0; work on main
> or a feat branch per Jo). Reference behaviour: Bash dsa.bash at
> powerpath-bash 7fa0b1a — where plan and Bash disagree, Bash wins.
>
> S0: generate golden parity fixtures from the Bash implementation
> (fixture trees + flag matrix per plan §4, NO_COLOR=1, fixed
> COLUMNS, LC_ALL=C.UTF-8), commit fixtures + regeneration script.
> S1: Rust binary core listing with parity: -a -d -l -i -j -f -s
> --lines -sp, exclusions -xf/-xd/-xdr, long flag aliases per
> plan §6b with equivalence tests, colors.conf + NO_COLOR,
> exit codes and stderr wording. Compact mode (-c/-af/-is/-mf)
> is NOT this slice; stub it with a clear not-yet error.
>
> Stop when: golden suite passes byte-for-byte for S1 scope,
> cargo test green, work committed on the branch (not merged, not
> released). Report: branch tip hash, golden matrix size, any
> deviation from Bash and why. Then stop and wait.

### Prompt 2 — compact tree (S2)

> Follow flowork. Implement slice S2 of DSA-BINARY-PLAN.md (Jo will give you the
> file). Repository: black-ether/dsa, continuing from the S1 tip
> Hana ACCEPTed.
> Reference behaviour: Bash dsa.bash at 7fa0b1a — Bash wins on
> disagreement.
>
> Scope: compact mode parity — -c (dirs first, chain flattening,
> column grid, run collapsing, test folding, git file list,
> dot-dirs, -l cap with hidden-level summary, -i numbering rules,
> --lines), -af auto-filter with footer, -is isolation incl.
> '-is bin', -mf/-mfd search. Extend the golden fixtures to cover
> this scope and pass byte-for-byte. Performance bar: 10,000-file
> compact tree ≤ 0.5s; report your measured number and machine.
>
> Stop when: full golden suite green, cargo test green, committed
> on the branch (not merged, not released). Report: branch tip
> hash, fixture additions, deviations, perf measurement. Then
> stop and wait.

### Prompt 3 — extras, wrappers, distribution (S3+S4)

> Follow flowork. Implement slices S3+S4 of DSA-BINARY-PLAN.md (Jo will give you
> the file). Repository: black-ether/dsa, continuing from the S2 tip
> Hana ACCEPTed.
>
> S3: -s in compact mode (plan §5 — the one deliberate change
> from Bash; gray size suffixes, recursive for dirs, combines
> with --lines) and agent mode --out FILE with one-line receipt
> (plan §7), documented in help + docs/agent-reference.md.
> S4: thin Bash + PowerShell wrappers (plan §6: $aN lifecycle
> incl. stale-tail unset, exit code/stderr untouched, binary
> discovery with clear missing-binary error, no Bash-logic
> fallback) and the distribution per plan §8 (do not release anything).
>
> Stop when: golden suite + wrapper tests green on this machine
> (Git Bash and PowerShell), committed (not released). Report: branch tip hash, wrapper protocol
> choice and why, what Jo should live-test. Then stop and wait.
> Cutover (S5, deleting Bash logic) is NOT authorised.
