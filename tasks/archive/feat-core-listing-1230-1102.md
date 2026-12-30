# feat-core-listing

## Outcome

Done

## Agent

Pi (DeepSeek-V4.1-Flash-1214)

## Timestamp

2026-12-30 11:02:00 CST

## Duration

34 minutes

## Task record path

C:\Users\ncode\scripts\dsa\tasks\archive\feat-core-listing-1230-1102.md

## Branch + hash (base)

feat/s0-s1-core-listing @ c9fd79d

## Branch + hash (done)

feat/s0-s1-core-listing @ ae70139

## Binary

Release build: `target/release/dsa.exe` (Windows), 1,870,848 bytes.
`cargo test` green on Windows and on WSL/Linux (Linux fixture-builder
check used a git stub because WSL has no git; S1 golden still passed).

## New tests

9 total:
- Unit (5): `colors::tests::style_parser_matches_bash`,
  `colors::tests::no_color_and_term_gating`,
  `colors::tests::config_file_parsing_and_precedence`,
  `tests::colored_renderer_uses_styles_and_gray_suffix`,
  `tests::format_size_units`.
- Integration (4): `golden_s1_byte_for_byte`,
  `long_flag_aliases_match_short_twins`,
  `compact_and_search_stubs_are_clear_not_yet_errors`,
  `redirected_output_is_plain_even_with_color_config`.

## Files

From git (`c9fd79d..ae70139`): 621 files changed, 4107 insertions,
0 deletions.
- Created root config: `.gitattributes`, `.gitignore`, `Cargo.toml`,
  `Cargo.lock`.
- Created source: `src/main.rs`, `src/colors.rs`, `src/glob.rs`,
  `src/metrics.rs`, `src/util.rs`.
- Created golden suite: `tests/golden.rs`, `tests/golden/` (fixture
  files, fixture builder, regeneration script, `cases.tsv`, 179 case
  expectations). Total 607 files under `tests/`.
- Removed: none.

## Leftovers

- Windows Git Bash `stat -L` mutates atime as a side effect, making
  Bash `-sp la`/`lad` unstable there; golden expectations use fixed
  fixture atimes generated through WSL/Linux Bash for those two cases
  and are documented in `tests/golden/README.md`.
- S0 committed 179 cases (150 S1 + 29 S2); only S1 runs in this slice.
  `-c/-af/-is/-mf/-mfd/--out` are explicit exit-2 not-yet stubs.
- Help text was expanded for the §6b long aliases and notes the
  not-yet stubs; therefore help is not compared against the old Bash
  golden output.
- `unicode-width` is already wired in for the S2 grid.

## Original prompt
