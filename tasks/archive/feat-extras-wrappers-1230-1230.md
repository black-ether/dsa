# feat-extras-wrappers

## Outcome

Done

## Agent

Pi (DeepSeek-V4.1-Flash-1214)

## Timestamp

2026-12-30 12:28:53 CST

## Duration

21 minutes

## Task record path

C:\Users\ncode\scripts\dsa\tasks\archive\feat-extras-wrappers-1230-1230.md

## Branch + hash (base)

feat/s3-s4-extras-wrappers @ d7c5e4d

## Branch + hash (done)

feat/s3-s4-extras-wrappers @ 72220a8

## Binary

target/release/dsa.exe (Windows release), 2,241,024 bytes;
version `dsa 0.1.0`.

## New tests

- Unit (6 new, 16 total): `compact::tests::compact_sizes_use_gray_and_combine_with_lines`,
  `indexvars::tests::bash_assignments_quote_and_count`,
  `indexvars::tests::powershell_assignments_quote_and_count`,
  `indexvars::tests::empty_listing_still_emits_zero_count`,
  `update::tests::asset_names_match_plan`,
  `update::tests::latest_release_json_selects_platform_asset`.
- Integration (7 new): `tests/features.rs`:
  `version_and_help_cover_s3_surface`,
  `compact_sizes_and_lines_work_together`,
  `agent_out_writes_plain_view_and_receipt`,
  `index_vars_file_protocol_works_for_both_shells`,
  `update_reports_up_to_date_against_mock_release`;
  `tests/wrappers.rs`: `bash_wrapper_lifecycle_and_discovery`,
  `powershell_wrapper_lifecycle_and_discovery` (runs PowerShell 5.1
  and PowerShell 7 on this machine).
- Golden matrix: 307 cases total (s1=149, s2=150, s3=8); added 8
  spec-authored S3 `-c -s` cases, removed obsolete Bash rejection
  `err-c-s` and old `--update` stub `err-update`.
- Evidence: `cargo test --offline` green on Windows (16 unit, 5
  features, 6 golden, 2 wrappers; wrapper tests exercise Git Bash,
  PowerShell 5.1 and PowerShell 7); WSL Debian Linux full suite green
  (16 unit, 5 features, 6 golden, 2 wrappers; Bash wrapper test runs,
  PowerShell skipped, golden fixture git repos via temporary shim).
- Packaging/bootstrap/update: release packaging produced
  `dsa-0.1.0-x86_64-pc-windows-msvc.zip` and
  `dsa-0.1.0-x86_64-unknown-linux-gnu.tar.gz` with binary + wrappers
  + README; local-archive `bootstrap.ps1` installed all four files and
  ran; local-archive `bootstrap.sh` installed all four files in WSL;
  `--update` replaced a copied binary in place on Windows (async
  PowerShell helper after process exit) and on Linux WSL, and reported
  up to date against a mock release JSON.

## Files

From git (`d7c5e4d..72220a8`): 47 files changed, 2489 insertions,
104 deletions (36 added, 7 modified, 6 deleted).
- Modified: `.gitignore`, `src/compact.rs`, `src/main.rs`,
  `tests/golden.rs`, `tests/golden/README.md`, `tests/golden/cases.tsv`,
  `tests/golden/regenerate.sh`.
- Created: `src/indexvars.rs`, `src/update.rs`, `wrappers/dsa.bash`,
  `wrappers/dsa.ps1`, `docs/agent-reference.md`, `README.md`,
  `bootstrap.sh`, `bootstrap.ps1`, `scripts/package-release.sh`,
  `.github/workflows/release.yml`, `tests/features.rs`,
  `tests/wrappers.rs`, and 24 S3 expected files under
  `tests/golden/expected/`.
- Removed: 6 obsolete golden expected files for `err-c-s` and
  `err-update`.
- Task record: this file adds 1 archived file in the final commit.
- Ignored local artifacts: `dist/` archives (not committed).

## Leftovers

- No release or tag was created, per instruction. The release workflow
  only triggers on `v*` tags.
- `--update` and bootstraps were tested with local archives and a
  `file://` mock release API, not against real GitHub Releases (none
  exist yet). On Windows the in-place replacement finishes about a
  second after `--update` exits via a hidden PowerShell helper.
- Golden S3 expectations are spec-authored from plan §5 (no Bash
  reference); `regenerate.sh` skips scope `s3` and preserves them.
- WSL has no Linux git; the two golden fixture repos used the same
  temporary git shim as S2. Windows tests used real git.
- Wrapper index paths on Windows use absolute `C:/...` display paths
  (same convention as JSON `FullName`), which work in both Git Bash
  and PowerShell; worth eyeballing during live test.
- PowerShell wrapper temp index file must end in `.ps1` (Windows
  PowerShell silently does nothing when dot-sourcing `.tmp`); it uses
  a GUID `.ps1` path and deletes it after use.
- S5 cutover and powerpath-bash were not touched.

## Original prompt
