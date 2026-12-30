# feat-bin-sum

## Outcome

Done

## Agent

Pi (DeepSeek-V4.1-Flash-1214)

## Timestamp

2026-12-30 14:18:21 CST

## Duration

17 minutes

## Task record path

C:\Users\ncode\scripts\dsa\tasks\archive\feat-bin-sum-1230-1418.md

## Branch + hash (base)

feat/bin-sum @ a8b4cec

## Branch + hash (done)

feat/bin-sum @ 24de2e0

## Binary

target/release/dsa.exe (Windows release), 3,429,888 bytes;
local installed copy updated at C:\Users\ncode\AppData\Local\dsa\bin\dsa.exe.

## Line-counter measurement (tokei vs current)

Benchmark: 10,000 Go files, 100 dirs, 5 MB total (Windows release):
- current `dsa -d --lines`: min 1.0599s, median 1.0688s, max 1.1887s
- tokei library (default-features=false, one parallel pass): min 0.2267s,
  median 0.2363s, max 0.2435s (~4.5x faster)
- dsa repo: current 0.5799s median vs tokei 0.0482s (~12x faster, but
  tokei skips unknown/binary files)

Decision: tokei is faster on recognized source trees, but it is not a
drop-in replacement for `--lines`: it ignores unknown extensions (for
example `.log`/`.dat`), counts an unterminated final line (fixture
`times/zulu.txt` is L0 in the wc-l contract vs 1 in tokei), parses
comments/UTF-8 and does not share dsa's symlink/exclusion/2 MiB-cap
semantics. Replacing the exact newline counter would break the golden
parity contract, so the existing exact counter is kept for `--lines`;
tokei 15.0.0 is added as a direct dependency (default features off) for
the new `-sum` language-aware classification.

## New tests

- Unit (2 new, 19 total): `filter::tests::binary_magic_detection_is_cross_platform`,
  `summary::tests::doc_and_test_path_classification`.
- Integration (2 new, 8 total in tests/features.rs):
  `bin_flag_shows_cross_platform_binaries_and_folders`,
  `summary_flag_reports_categories_and_percentages`.
- Golden alias coverage: `-bin` vs `--bin`, `-sum` vs `--summary` added
  to `long_flag_aliases_match_short_twins`; 307 existing golden cases
  remain byte-for-byte green.
- Evidence: `cargo test --offline` green on Windows (19 unit, 8 features,
  6 golden, 2 wrappers; wrapper tests cover Git Bash, PowerShell 5.1
  and 7); WSL Debian Linux full suite green (19/8/6/2) after fetching
  Linux-only `iana-time-zone` (absent from Windows cache); fake git shim
  for golden fixture repos as before.

## Files

From git (`a8b4cec..24de2e0`): 10 files changed, 1936 insertions,
29 deletions (1 added, 9 modified, 0 removed).
- Modified: `Cargo.toml`, `Cargo.lock`, `README.md`,
  `docs/agent-reference.md`, `src/compact.rs`, `src/filter.rs`,
  `src/main.rs`, `tests/features.rs`, `tests/golden.rs`.
- Created: `src/summary.rs`.
- Task record: this archived file in the final commit.

## Leftovers

- Direct dependencies are now three crates (`regex`, `unicode-width`,
  `tokei`), diverging from plan §10's two-crate limit; tokei with
  default features off still resolves many transitive crates and grows
  Cargo.lock to 1,502 lines.
- `-sum` uses tokei's supported-language/ignore behavior: unknown and
  binary files are skipped; `.gitignore` and hidden files are respected
  unless `-a` is given; `.git` is always excluded. Docs files (doc
  paths/extensions) count all lines; test paths/names count as tests;
  comments are tokei comment lines in code files; production/tests keep
  remaining non-comment lines including blanks; percentages are of the
  counted total (sums to 100%).
- `-bin` uses a strict detector for actual binary extensions/magic
  (ELF, Mach-O thin/fat, PE, wasm, Java class, ar) across Linux/macOS/
  Windows, so executable text scripts are excluded (legacy `-is bin`
  keeps its previous extensionless-executable behavior). `-bin` also
  implies sizes and full-depth search unless `-l` caps it; ancestor
  folder sizes are shown too.
- Installed `dsa.exe` in `%LOCALAPPDATA%\dsa\bin` was refreshed with the
  new release build.
- Local `dist/` artifacts from earlier packaging remain ignored.

## Original prompt
