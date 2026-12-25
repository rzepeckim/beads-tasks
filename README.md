<div align="center">

<img src="docs/assets/icon.png" width="128" alt="Beads Tasks icon">

# Beads Tasks

**Every Beads project, sprint and task in a fast, native Mac app.**

AppKit and Rust. No web view, no account, no server.

[![CI](https://github.com/rzepeckim/beads-tasks/actions/workflows/ci.yml/badge.svg)](https://github.com/rzepeckim/beads-tasks/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/rzepeckim/beads-tasks)](https://github.com/rzepeckim/beads-tasks/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![macOS 14+](https://img.shields.io/badge/macOS-14%2B-black)

[**Download**](https://github.com/rzepeckim/beads-tasks/releases/latest) · [Website](https://rzepeckim.github.io/beads-tasks/) · [Documentation](https://rzepeckim.github.io/beads-tasks/guide.html) · [Install](#install) · [Shortcuts](#keyboard-shortcuts) · [Contributing](CONTRIBUTING.md)

<img src="docs/assets/main.png" alt="Main window with callouts">

</div>

## Why

[Beads](https://github.com/gastownhall/beads) (`bd`) is a dependency-aware issue tracker that lives next to your code. Beads Tasks is its window on the Mac: what is running, what comes next, what is blocked and how long things took, across all your projects.

## Light on your Mac

<img src="docs/assets/weight.png" alt="Idle memory footprint 56 MB, idle CPU 0%, download size 1.2 MB, no web view or browser engine">

Measured with `footprint` and `ps` on an Apple silicon Mac, about 50 seconds after launch, with three demo projects (32 tasks). The short-lived `bd` processes that read the data are not included.

## Features

### Every project on one page

The app starts with an overview: what is in progress right now in all projects, how each project stands and what was finished last. It updates by itself when `bd` changes something, which helps when several people or scripts work at once.

<img src="docs/assets/overview.png" alt="Overview of three projects">

### The whole task, at a glance

Every field edits in place, blockers are listed, and the timeline shows the time between steps, newest first.

<img src="docs/assets/detail.png" alt="Task inspector">

### Filter by state

One click on a tile (queue, in progress, blocked, deferred, done) or on a colour of the bar shows those tasks. The colours follow the order of the tiles, and pointing at one tells you what it is and how many tasks it holds. A second click on the active tile shows everything.

### Filter bar

The bar above the list is always there. Add a filter with **Filter** or <kbd>F</kbd>, pick a column and values, and click any part of a filter to change it. Text columns also take regular expressions. Right-clicking a column header works too.

<img src="docs/assets/filter.png" alt="Column filters">

### Search or run

The magnifying glass in the toolbar or <kbd>⌘K</kbd> finds a task of any project by ID or title and runs what you would otherwise look for in menus: status, priority, sprint, assignee, estimate, due date, copy formats, views and more. <kbd>Tab</kbd> on a task lists its actions, and <kbd>⌘F</kbd> narrows the current list to the text you type.

<img src="docs/assets/palette.png" alt="Search or run">

### Create tasks and sprints

The **+** button creates a task, bug, feature, chore, epic, decision or sprint. Common fields come first; the rest open under *Other fields*.

| New task | New sprint |
|:---:|:---:|
| <img src="docs/assets/compose.png" alt="New task"> | <img src="docs/assets/new-sprint.png" alt="New sprint"> |

### Change many tasks at once

<img src="docs/assets/multi.png" alt="Several tasks selected">

### See what changed

The Activity window lists recent changes in all projects, or only the ones made in the app. Double-click a row to open the task.

<img src="docs/assets/activity.png" alt="Activity window">

### At home on the Mac

| Light appearance | All tasks |
|:---:|:---:|
| <img src="docs/assets/light.png" alt="Light appearance"> | <img src="docs/assets/sprint.png" alt="All tasks of a project"> |

Settings (<kbd>⌘,</kbd>) cover appearance, the start view, row height, columns, the Dock badge, confirmations and which `bd` to use. The [documentation](https://rzepeckim.github.io/beads-tasks/guide.html#settings) shows every option.

Also: a guided tour of the window on first launch, back and forward between tasks, a clickable project › sprint path, a numbered queue that follows dependencies, drag and drop, undo, native confirmations before destructive changes, a Dock badge and a column picker.

## Install

Requires macOS 14 or later and `bd`:

```sh
brew install beads
curl -fsSL https://raw.githubusercontent.com/rzepeckim/beads-tasks/main/scripts/install.sh | sh
```

The script downloads the latest release, checks its SHA-256 and copies the app to `/Applications`.

You can also download the zip from [Releases](https://github.com/rzepeckim/beads-tasks/releases/latest). The app is signed ad hoc and **not notarized**, so macOS blocks a browser download on first launch: open it once, then allow it in **System Settings → Privacy & Security → Open Anyway**.

Then add a project folder that contains `.beads` with ⌘O, or drag it onto the sidebar.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| ⌘K | Search or run |
| ⌘O / ⌘N / ⌘R | Add project, new task, refresh |
| ⌘F | Narrow the list by text |
| F, ⇧⌘F | Add a filter |
| ⌘1 | Overview of all projects |
| ⌘[ / ⌘] | Back, forward |
| ⌘Y | Activity window |
| ⌘, | Settings |
| Return, E | Rename, edit description |
| C, S, P, Delete | New task, status, priority, delete |
| ⇧⌘Return | Mark selection as done |
| ⌘Z / ⇧⌘Z | Undo, redo |
| ⌘C / ⇧⌘C | Copy ID and title, copy IDs |

## How it works

- Reads use `bd --readonly export` and `bd --readonly ready`. Edits run `bd --sandbox`, so they stay on your Mac until you run `bd dolt push`. The app makes no network connections of its own. The activity log is kept in `~/Library/Application Support/Beads Tasks`.
- A task has a set order only when `blocks` dependencies link it to other unfinished tasks. The *Step* column shows `step/steps`.
- A sprint is a `sprint-*` label, so it exists as long as at least one task carries it.
- Time is wall-clock from start to close, idle time included.
- Undo covers changes to task fields, not comments, new tasks or deletions.

## Build from source

```sh
scripts/bundle.sh       # -> dist/Beads Tasks.app
cargo test
BEADS_PROJECT=<dir> cargo test loads_real -- --ignored --nocapture   # reads a real project
BEADS_SCRATCH=<dir> cargo test edits_and_undo -- --ignored           # writes to a throwaway project
scripts/try-demo.sh     # separate app with invented demo projects
scripts/screenshots.sh && swift scripts/annotate.swift target/screenshots docs/assets
scripts/site-images.sh  # pictures of the website, needs cwebp
```

## Related projects

Other Mac apps for Beads, each with its own take: [Beadazzle](https://github.com/Mosnar/beadazzle), [Beads Tracker](https://github.com/cngarrison/beads-tracker), [Beadster](https://github.com/beadster/beadster). See also the [community tools list](https://github.com/gastownhall/beads/blob/main/docs/community-tools.md).

## License

[MIT](LICENSE). Independent project, not affiliated with the Beads authors.
