# Golden parity fixtures

Fixtures and expectations are generated from the Bash reference
`dsa.bash` at powerpath-bash `7fa0b1a`.

- `fixtures/` contains the committed fixture files.
- `fixture_builder.sh DEST` materialises the trees deterministically:
  empty directories, symlinks, the git fixture, and fixed timestamps.
- `cases.tsv` is the case manifest: `id`, `scope` (`s1`, `s2`, `s3`), fixture
  name, then one tab-separated argument per column. The `gev`, `gitbin`,
  `match` and `noise` fixtures extend S2 coverage for compact mode, auto
  filter (including bulk binary dropping), isolation, exact-name search,
  git file lists and `-is bin` sizing.
- `expected/<id>.{stdout,stderr,exit}` holds the reference capture with
  `NO_COLOR=1`, `COLUMNS=100`, `LC_ALL=C.UTF-8`.
- `regenerate.sh` rebuilds the s1/s2 expectations. Set `DSA_BASH` to the
  Bash reference path if it is not next to this repository. `s3` cases
  are spec-authored for plan §5 (`-s` in compact mode has no Bash
  reference) and are skipped by regeneration. The old Bash rejection
  case `err-c-s` and the old `--update` stub case `err-update` were
  removed because S3/S4 deliberately replace that behaviour.

Absolute fixture paths in JSON/stdout are normalised to `{ROOT}` so the
expectations are portable across checkouts and operating systems.

Note on `-sp la`/`lad`: Git Bash's `stat -L` updates atime as a side
effect on Windows, making those two cases unstable there. The
regeneration script runs those two cases through WSL/Linux Bash when
available; on Linux it naturally uses Linux Bash. Access-time fixture
values are fixed explicitly by the builder.

The Rust integration test `tests/golden.rs` runs all `s1`, `s2` and
`s3` cases byte-for-byte and checks the long-flag aliases against their
short twins. Wrapper, agent-mode and index-vars protocol tests live in
`tests/features.rs` and `tests/wrappers.rs`. `-mf` age cases expect the builder's `match/fresh` file
to be recent and the fixed 2020 fixture files to be old.
