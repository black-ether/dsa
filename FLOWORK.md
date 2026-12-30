# Flowork

Triggered only when the prompt says **follow flowork**
(see `AGENTS.md`). Applies to that one task.

## Task record

One record file per task, created at task start, filled in as the
task proceeds, finalised before the final answer.

- Folder: `tasks/` in the repo root. Records stay there; no
  archive step.
- File name: `tasks/YYYY-MM-DD-HHMM-<slug>.md`
  - date/time = task start, local time of the machine running it
  - `<slug>` = short kebab-case name for the task
  - example: `tasks/2026-12-30-1030-s1-core-listing.md`

## Record contents

Necessary — every record, every task:

- **Outcome** — what was achieved, or that it failed/blocked and why
- **Agent** — who ran the task (name/model)
- **Timestamp** — task start, with timezone
- **Duration** — wall-clock time the task took
- **Task record path** — absolute path of this file, in the
  platform's native form (e.g. `C:\Users\...\tasks\....md` on
  Windows, `/home/.../tasks/....md` on Unix)

Task-dependent — include when the task touches them, omit otherwise:

- **Branch + hash** — current branch and short commit hash at end
- **Binary** — if a binary was built: build it, report its size.
  Keep it simple.
- **New tests** — count and names of tests added
- **Files** — modified / created / removed, from git
  (`git status` / `git diff --stat`), not from memory
- **Leftovers** — problems noticed, frictions during the task,
  briefly

## Commits and push

- Commit at major steps, not only at the end.
- Push only if the task completed successfully. A failed or
  blocked task keeps its commits local; say so in the record.

## Final answer

Reply with the outcome and the task record path, nothing else.
