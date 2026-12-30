# feat-map-subcommand

## Outcome

Done

## Agent

Pi (DeepSeek-V4.1-Flash-1214)

## Timestamp

2026-12-30 17:45 CST (+0800)

## Duration

3 minutes

## Task record path

C:\Users\ncode\scripts\dsa\tasks\archive\feat-map-subcommand-1230-1745.md

## Branch + hash (base)

feat/bin-sum @ e4bff21

## Branch + hash (done)

feat/bin-sum @ c4ae1a0

## Binary

target/release/dsa.exe (Windows release), 3,489,792 bytes.

## New tests

1 new test: `tests/features.rs::map_zero_matches_preset_flags_and_hides_auto_filter_note`
(also extended `version_and_help_cover_s3_surface` for help text).

## Files

From git (`e4bff21..c4ae1a0`): 15 files changed, 67 insertions,
54 deletions (0 added, 15 modified, 0 removed).
- Modified: `README.md`, `docs/agent-reference.md`, `src/compact.rs`,
  `src/main.rs`, `tests/features.rs` and 10 golden expected stdout files
  with the auto-filter footer line removed.
- Task record: this archived file in the final commit.

## Leftovers

- `dsa map 0 [PATH]` injects the preset flags before remaining arguments,
  so extra flags/paths still combine with the preset.
- `cargo test --offline` green on Windows (27 unit, 16 features, 6 golden,
  2 wrappers).

## Original prompt

follow flowork, remove the "auto filter: only c,cpp,cs,dart,ex,go,java,js,kt,lua,php,ps1,py,rb,rs,scala,sh,swift,toml,ts,tsx exclude fixtures; drop -af to show everything" from showing.
add dsa map sub command, make dsa map 0 show exacly what `dsa -bin --lines -d -c -af -sum -xd "archive"` would show.
