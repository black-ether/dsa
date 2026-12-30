# feat-compact

## Outcome

Done

## Agent

Pi (DeepSeek-V4.1-Flash-1214)

## Timestamp

2026-12-30 11:41:54 CST

## Duration

41 minutes

## Task record path

C:\Users\ncode\scripts\dsa\tasks\archive\feat-compact-1230-1142.md

## Branch + hash (base)

feat/s2-compact @ d7713e3

## Branch + hash (done)

feat/s2-compact @ d6524ae

## Binary

target/release/dsa.exe (Windows release), 2,176,000 bytes.

## Performance

10,000-file tree (100 dirs x 100 files, unique names): `dsa -c`
min 0.1263s, median 0.1429s, max 0.1673s (7 runs, release build).
Run-collapse shape 10,000 files: min 0.1222s, median 0.1446s, max
0.1657s (9 runs). Machine: Intel Core i7-8750H CPU @ 2.20GHz
(6 cores / 12 threads), 32 GB RAM, Windows 11 Home 10.0.26300
64-bit. Target <= 0.5s.

## New tests

Added 7 tests plus expanded golden matrix:
- Unit (5): `compact::tests::run_key_shapes_match_bash`,
  `compact::tests::test_subject_rules_match_bash`,
  `compact::tests::bin_size_units_match_compact_format`,
  `compact::tests::compact_colors_highlight_long_lines_bold_white`,
  `compact::tests::isolate_glob_matching_is_case_insensitive`.
- Integration (2): `isolate_spellings_are_equivalent`,
  `unquoted_isolate_shell_glob_is_consumed`. Also renamed/expanded
  `golden_s1_byte_for_byte` -> `golden_suite_byte_for_byte` (s1+s2)
  and replaced the S1 stub test with `compact_flag_errors_and_agent_stub`.
- Golden cases: 179 -> 301 (s1=150, s2=151); 122 new cases across
  new fixtures `gev`, `gitbin`, `match`, `noise`.
- `cargo test --offline` green on Windows and on a Linux WSL copy
  (Linux copy used a temporary git-compatible shim for fixture repos
  because WSL has no Linux git installed).

## Files

From git (`d7713e3..d6524ae`): 506 files changed, 3769 insertions,
93 deletions (499 added, 7 modified, 0 removed).
- Modified: `src/glob.rs`, `src/main.rs`, `src/util.rs`,
  `tests/golden.rs`, `tests/golden/README.md`, `tests/golden/cases.tsv`,
  `tests/golden/fixture_builder.sh`.
- Created: `src/compact.rs`, `src/filter.rs`, fixtures under
  `tests/golden/fixtures/{gev,gitbin,match,noise}/`, and 366 new
  expected files under `tests/golden/expected/`.
- Removed: none.

## Leftovers

- `-c -s` keeps the Bash 7fa0b1a rejection (deliberate change is S3
  §5); `--out` still exits 2 not implemented (S3 agent mode).
- Windows `-is bin` extensionless executable detection mirrors
  MSYS/Git Bash (PE `MZ` or `#!` head); Linux uses mode bits. Golden
  fixtures pin both.
- `match-mf-age` relies on fixture_builder touching `match/fresh` to
  current time; fixed 2020 files are older than 86400s.
- Auto-filter footer noise-extension order replicates Bash associative
  array FNV-1 bucket order (pinned by `noise` fixture).
- Windows Git Bash's stat side-effect note for atime sorts remains as
  documented in S0/S1.

## Original prompt
