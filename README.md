# Beads Viewer

Small native macOS (AppKit) reader for [beads](https://github.com/gastownhall/beads) projects, written in Rust.
It is read-only: data comes from `bd --readonly export` and `bd --readonly ready`.

```sh
scripts/bundle.sh                 # -> dist/Beads Viewer.app
cargo test
BEADS_PROJECT=<dir> cargo test -- --ignored --nocapture   # against a real project
```

Requires macOS 14+ and `bd` on the machine.

## Use

- Cmd-O add project folder, Cmd-R refresh, Cmd-F search, Cmd-, settings.
- Shift-click and Cmd-click select several tasks, Cmd-A all. Cmd-C copies ID and title, Cmd-Shift-C the IDs.
- Right-click a task for more copy formats, its sprint and the project folder; right-click a project to reveal,
  copy its path or remove it from the list.
- The summary above the list shows task figures, the age of the work in progress and, for a whole project, sprints.
- Lists refresh on their own when `.beads/last-touched` changes. After `bd dolt pull` use Cmd-R.

## Rules

- A task has a set order only when `blocks` dependencies link it to other unfinished, not deferred tasks.
  The "Step" column shows `step/steps`; the rest of the queue follows `bd ready` without numbers.
- Time is wall-clock from `started_at` to `closed_at` (or now), idle time included.
  Tasks closed without ever being started have none.
