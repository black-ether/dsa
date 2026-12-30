# fix-bin-ignore-depth

## Outcome

Done

## Agent

Pi (DeepSeek-V4.1-Flash-1214)

## Timestamp

2026-12-30 17:19 CST

## Duration

4 minutes

## Task record path

C:\Users\ncode\scripts\dsa\tasks\archive\fix-bin-ignore-depth-1230-1719.md

## Branch + hash (base)

feat/bin-sum @ 10dec1f

## Branch + hash (done)

feat/bin-sum @ dba96c5

## Binary

target/release/dsa.exe (Windows release), 3,495,424 bytes.

## New tests

No new test functions; extended
`tests/features.rs::bin_flag_shows_cross_platform_binaries_and_folders`
to assert `-bin -l 1`, `-c -bin -l 1`, `-j -bin -l 1`, and mixed
`-bin -is ... -l 0` always show deep binaries while normal filters
still respect `-l`.

## Files

From git (`10dec1f..dba96c5`): 4 files changed, 81 insertions,
18 deletions (0 added, 4 modified, 0 removed).
- Modified: `docs/agent-reference.md`, `src/compact.rs`, `src/main.rs`,
  `tests/features.rs`.
- Task record: this archived file in the final commit.

## Leftovers

- `-l` still limits normal listings combined with `-bin` filters; only
  binaries and their ancestor folders ignore the depth cap.
- `cargo test` green on Windows (27 unit, 15 features, 6 golden,
  2 wrappers).

## Original prompt

follo flowork, make -bin flag ingnore -l depth and always show the binary no matter which depth -l has set
