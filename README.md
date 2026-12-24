# Beads Viewer

Small native macOS (AppKit) viewer and editor for [beads](https://github.com/gastownhall/beads) projects, written in Rust.
Data comes from `bd --readonly export` and `bd --readonly ready`. Edits run `bd` with `--sandbox`: they stay on this
machine until `bd dolt push`.

```sh
scripts/bundle.sh                 # -> dist/Beads Viewer.app
cargo test
BEADS_PROJECT=<dir> cargo test loads_real -- --ignored --nocapture   # reads a real project
BEADS_SCRATCH=<dir> cargo test edits_and_undo -- --ignored   # writes to a throwaway project
```

Requires macOS 14+ and `bd` on the machine.

## Use

- Cmd-O add project folder (or drag it onto the sidebar), Cmd-N new task, Cmd-R refresh, Cmd-F search,
  Cmd-, settings.
- Shift-click and Cmd-click select several tasks, Cmd-A all. Cmd-C copies ID and title, Cmd-Shift-C the IDs.
  Rows can be dragged into other apps as text.
- Right-click a task to change status, priority, type, sprint, due or defer date, to copy or delete it.
  Right-click a project to reveal, copy its path or remove it from the list. Right-click the table header to
  choose columns.
- The bar above the list shows task counts; click one to filter.

## Edit

- The inspector edits title, status, priority, type, sprint, assignee, labels, estimate, dates and the text
  sections, and adds comments. Its activity list is a timeline with the time between events.
- With the list focused: Return rename, E description, C new task, S status, P priority, Delete delete.
- Cmd-Shift-Return marks the selection as done. In the text editor Cmd-Return saves and Esc cancels.
- Cmd-Z and Cmd-Shift-Z undo and redo changes to tasks. Comments, new tasks and deletions cannot be undone.
- Changing the assignee of claimed work asks first; so does closing and deleting.
- Lists refresh on their own when `.beads/last-touched` changes. After `bd dolt pull` use Cmd-R.

## Rules

- A task has a set order only when `blocks` dependencies link it to other unfinished, not deferred tasks.
  The "Step" column shows `step/steps`; the rest of the queue follows `bd ready` without numbers.
- Time is wall-clock from `started_at` to `closed_at` (or now), idle time included.
  Tasks closed without ever being started have none.
