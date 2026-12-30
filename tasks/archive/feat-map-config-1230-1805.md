# feat-map-config

## Outcome

Done

## Agent

Pi (DeepSeek-V4.1-Flash-1214)

## Timestamp

2026-12-30 18:05 CST (+0800)

## Duration

3 minutes

## Task record path

C:\Users\ncode\scripts\dsa\tasks\archive\feat-map-config-1230-1805.md

## Branch + hash (base)

feat/bin-sum @ 463e8cb

## Branch + hash (done)

feat/bin-sum @ c88d669

## Binary

target/release/dsa.exe (Windows release), 3,511,296 bytes.

## New tests

6 new test functions:
- `src/mapconfig.rs::tests::parses_map_lines_and_quotes`
- `src/mapconfig.rs::tests::parses_whole_value_quoted_like_prompt`
- `src/mapconfig.rs::tests::reports_bad_lines_with_line_numbers`
- `src/project.rs::tests::source_extension_uses_highest_source_line_share_excluding_md_txt`
- `tests/features.rs::map_presets_come_from_project_root_config`
- `tests/features.rs::source_flag_auto_isolates_dominant_source_extension`
Also extended existing help and map-zero feature assertions.

## Files

From git (`463e8cb..c88d669`): 8 files changed, 466 insertions,
14 deletions (2 added, 6 modified, 0 removed).
- Added: `.dsa-map`, `src/mapconfig.rs`.
- Modified: `README.md`, `docs/agent-reference.md`, `src/compact.rs`,
  `src/main.rs`, `src/project.rs`, `tests/features.rs`.
- Task record: this archived file in the final commit.

## Leftovers

- Built-in map 0 now excludes `archive,fixtures`; `.dsa-map` in the
  project root can override or add presets using `map NAME: ARGS` lines.
- `--source` isolates the dominant source extension by tokei line share
  (excluding `.txt`/`.md`); if no recognized source extension exists it
  leaves the listing unfiltered.
- `cargo test --offline` green on Windows (31 unit, 18 features, 6 golden,
  2 wrappers).

## Original prompt

add fixtures to it so it's "archive,fixtures" and make this user configerbal in a file in project root.something like:
map 0: "-bin --lines -d -c -af -sum -xd "archive,fixture"
map 1: "-bin --lines -c -af -sum -xd "archive,fixtures" --source"

the --source is a new flag hasn't been implmented yet and you can do tha next. similar to -is "*.rs" but instead of manually input the file extension based on the repo, it auto detect the type of source code by which type of extention take highest percentage, exclude txt and md.
follow flowork
