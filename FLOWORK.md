# Flowork

Triggered only when the prompt says **follow flowork**
(see `AGENTS.md`). Applies to that one task.

## Task record

One record file per task, created at task start, filled in as the
task proceeds, finalised before the final answer.

- Created in `tasks/current/` in the repo root.
- File name: `tasks/current/<type>-<name>-<MMDD-HHmm>.md`
  - `<type>` = task kind, e.g. `feat`, `fix`, `docs`, `eval`
  - `<name>` = short kebab-case name for the task
  - date/time = task start, local time of the machine running it
  - example: `tasks/current/feat-core-listing-1230-1030.md`
- Before the final commit: if the outcome is Done, move the record
  to `tasks/archive/` (same file name) and update the record path
  inside it to the archived location. If Partly Done or Not Done,
  leave it in `tasks/current/`.

## Record contents

Necessary — every record, every task:

- **Outcome** — Done / Partly Done / Not Done; if not Done, one
  line saying why
- **Agent** — who ran the task (name/model)
- **Timestamp** — task start, with timezone
- **Duration** — wall-clock time the task took
- **Task record path** — absolute path of this file, in the
  platform's native form (e.g. `C:\Users\...\tasks\archive\....md`
  on Windows, `/home/.../tasks/archive/....md` on Unix). This is
  the final location, after any archive move.

Task-dependent — include when the task touches them, omit otherwise:

- **Branch + hash (base)** — branch and short commit hash the task
  started from
- **Branch + hash (done)** — branch and short commit hash when the
  task finished
- **Binary** — if a binary was built: build it, report its size.
  Keep it simple.
- **New tests** — count and names of tests added
- **Files** — modified / created / removed, from git
  (`git status` / `git diff --stat`), not from memory
- **Leftovers** — problems noticed, frictions during the task,
  briefly

Every record ends with this header, left blank by the agent
(Jo may paste the original prompt under it at any time):

```markdown
## Original prompt
```

The agent owns everything above `## Original prompt`; Jo owns
everything under it. The agent never writes at or after that
header: fill fields with targeted edits above the header, never
rewrite the whole record. That way Jo's pasted prompt survives
finalising without the agent needing to re-read it.

## Commits and push

- Commit at major steps, not only at the end.
- Stage and add any task record changes (including the archive
  move) before the final commit, so the record lands in it.
- Push only if the task completed successfully. A failed or
  blocked task keeps its commits local; say so in the record.

## Final answer

Reply with the outcome, the task record path, and — when the task
touched git — branch, short hash, and pushed or not. Nothing else.

Example: `Done. main c8db0c0, pushed. C:\Users\ncode\scripts\dsa\tasks\archive\feat-core-listing-1230-1030.md`
