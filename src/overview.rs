//! The start page: what runs now, the state of every project and what was
//! finished last, collected from all projects. No UI code here.

use crate::model::{Figures, Filter, Issue, Snapshot};
use crate::time;
use std::cmp::Reverse;

/// How many finished tasks are worth a look.
const FINISHED: usize = 10;

/// A project as the page needs it, in the order of the sidebar.
pub struct Source<'a> {
    pub name: String,
    pub snapshot: Option<&'a Snapshot>,
    pub error: Option<&'a str>,
}

/// Texts are final, so two equal lines need no redraw.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Heading(&'static str, Option<usize>),
    /// Every project is loaded and none has a running task.
    Idle,
    Running(Task),
    Project(Summary),
    Finished(Task),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    /// Position of the project in the sidebar.
    pub project: usize,
    pub project_name: String,
    pub id: String,
    pub title: String,
    pub assignee: String,
    /// How long it has been running, or how long it took.
    pub elapsed: Option<String>,
    /// How long ago it was finished.
    pub finished: String,
    pub started_at: String,
    pub closed_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub project: usize,
    pub name: String,
    /// `None` until the project is loaded.
    pub figures: Option<Figures>,
    pub error: Option<String>,
    pub changed: String,
    pub changed_at: Option<i64>,
}

impl Summary {
    /// What is left to do, without the zeros.
    pub fn counts(&self) -> String {
        let Some(figures) = &self.figures else {
            return "Loading…".into();
        };
        let parts: Vec<String> = [
            (figures.in_progress, "running"),
            (figures.to_do, "ready"),
            (figures.blocked, "blocked"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, name)| format!("{count} {name}"))
        .collect();
        if parts.is_empty() {
            return "No open tasks".into();
        }
        parts.join(" · ")
    }
}

impl Line {
    /// The project and, for a task, its id. Stays the same when a running task
    /// moves on to the finished ones.
    pub fn key(&self) -> Option<(usize, Option<&str>)> {
        match self {
            Line::Running(task) | Line::Finished(task) => Some((task.project, Some(&task.id))),
            Line::Project(summary) => Some((summary.project, None)),
            Line::Heading(..) | Line::Idle => None,
        }
    }
}

fn task(project: usize, name: &str, issue: &Issue, now: i64) -> Task {
    Task {
        project,
        project_name: name.to_string(),
        id: issue.id.clone(),
        title: issue.title.clone(),
        assignee: issue.assignee.clone(),
        elapsed: issue.elapsed(now).map(time::duration),
        finished: time::parse(&issue.closed_at).map_or_else(String::new, |at| time::ago(now - at)),
        started_at: issue.started_at.clone(),
        closed_at: issue.closed_at.clone(),
    }
}

fn summary(project: usize, source: &Source, now: i64) -> Summary {
    let changed_at = source.snapshot.and_then(|s| {
        s.issues
            .iter()
            .filter_map(|i| time::parse(&i.updated_at))
            .max()
    });
    Summary {
        project,
        name: source.name.clone(),
        figures: source.snapshot.map(|s| Figures {
            // Would make the line differ every second and is not shown.
            longest: None,
            ..s.figures(None, now)
        }),
        error: source.error.map(String::from),
        changed: changed_at.map_or_else(String::new, |at| time::ago(now - at)),
        changed_at,
    }
}

/// The lines of the page. Sections without content are left out.
pub fn lines(sources: &[Source], now: i64) -> Vec<Line> {
    let tasks = |filter: Filter| {
        sources
            .iter()
            .enumerate()
            .filter_map(|(index, source)| Some((index, source, source.snapshot?)))
            .flat_map(move |(index, source, snapshot)| {
                snapshot
                    .issues
                    .iter()
                    .filter(move |issue| snapshot.matches(issue, filter))
                    .map(move |issue| (index, source, issue))
            })
    };
    let mut lines = Vec::new();

    let mut running: Vec<_> = tasks(Filter::InProgress).collect();
    running.sort_by_key(|(.., issue)| Reverse(time::parse(&issue.started_at)));
    if !running.is_empty() {
        lines.push(Line::Heading("In progress", Some(running.len())));
        lines.extend(
            running.iter().map(|(index, source, issue)| {
                Line::Running(task(*index, &source.name, issue, now))
            }),
        );
    } else if sources
        .iter()
        .all(|s| s.snapshot.is_some() || s.error.is_some())
        && !sources.is_empty()
    {
        lines.push(Line::Idle);
    }

    let mut projects: Vec<Summary> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| summary(index, source, now))
        .collect();
    projects.sort_by_key(|p| {
        let active = p.figures.as_ref().is_some_and(|f| f.in_progress > 0);
        Reverse((active, p.changed_at))
    });
    if !projects.is_empty() {
        lines.push(Line::Heading("Projects", None));
        lines.extend(projects.into_iter().map(Line::Project));
    }

    let mut finished: Vec<_> = tasks(Filter::Done)
        .filter_map(|(index, source, issue)| {
            Some((time::parse(&issue.closed_at)?, index, source, issue))
        })
        .collect();
    finished.sort_by_key(|(at, ..)| Reverse(*at));
    finished.truncate(FINISHED);
    if !finished.is_empty() {
        lines.push(Line::Heading("Finished", None));
        lines.extend(finished.iter().map(|(_, index, source, issue)| {
            Line::Finished(task(*index, &source.name, issue, now))
        }));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(id: &str, status: &str, started: i64, closed: i64, updated: i64) -> Issue {
        let stamp = |at: i64| {
            if at > 0 {
                time::format(at)
            } else {
                String::new()
            }
        };
        Issue {
            id: id.into(),
            title: format!("Title {id}"),
            status: status.into(),
            started_at: stamp(started),
            closed_at: stamp(closed),
            updated_at: stamp(updated),
            ..Issue::default()
        }
    }

    fn source<'a>(name: &str, snapshot: &'a Snapshot) -> Source<'a> {
        Source {
            name: name.into(),
            snapshot: Some(snapshot),
            error: None,
        }
    }

    /// Headings, projects by name and tasks by id.
    fn names(lines: &[Line]) -> Vec<&str> {
        lines
            .iter()
            .map(|line| match line {
                Line::Heading(title, _) => title,
                Line::Idle => "idle",
                Line::Project(project) => &project.name,
                Line::Running(task) | Line::Finished(task) => &task.id,
            })
            .collect()
    }

    #[test]
    fn running_work_of_all_projects_comes_newest_first() {
        let a = Snapshot::new(
            vec![
                issue("a-1", "in_progress", 1000, 0, 1000),
                issue("a-2", "in_progress", 0, 0, 1000),
                issue("a-3", "closed", 100, 700, 700),
            ],
            Vec::new(),
        );
        let b = Snapshot::new(
            vec![
                issue("b-1", "in_progress", 2000, 0, 2000),
                issue("b-2", "closed", 100, 900, 900),
            ],
            Vec::new(),
        );
        let quiet = Snapshot::new(vec![issue("c-1", "open", 0, 0, 9000)], Vec::new());
        let lines = lines(
            &[source("quiet", &quiet), source("a", &a), source("b", &b)],
            2600,
        );
        assert_eq!(
            names(&lines),
            [
                "In progress",
                "b-1",
                "a-1",
                // Without a start time it cannot be newer than the others.
                "a-2",
                "Projects",
                // Active ones first, although the quiet one changed last.
                "b",
                "a",
                "quiet",
                "Finished",
                "b-2",
                "a-3"
            ]
        );
        assert_eq!(lines[0], Line::Heading("In progress", Some(3)));
        assert_eq!(lines[1].key(), Some((2, Some("b-1"))));
        let Line::Running(newest) = &lines[1] else {
            panic!("a running task");
        };
        assert_eq!(newest.elapsed.as_deref(), Some("10 min"));
        let Line::Finished(last) = &lines[9] else {
            panic!("a finished task");
        };
        assert_eq!(last.elapsed.as_deref(), Some("13 min"));
        assert_eq!(last.finished, "28 min ago");
    }

    #[test]
    fn only_the_latest_finished_tasks_are_listed() {
        let all = (1..=15)
            .map(|n| issue(&format!("x-{n}"), "closed", n, n * 100, n * 100))
            .collect();
        let snapshot = Snapshot::new(all, Vec::new());
        let lines = lines(&[source("x", &snapshot)], 5000);
        let finished: Vec<&str> = names(&lines).into_iter().skip(4).collect();
        assert_eq!(finished.len(), FINISHED);
        assert_eq!((finished[0], finished[9]), ("x-15", "x-6"));
        assert_eq!(names(&lines)[..4], ["idle", "Projects", "x", "Finished"]);
    }

    #[test]
    fn nothing_is_called_idle_before_it_is_loaded() {
        let loading = || Source {
            name: "x".into(),
            snapshot: None,
            error: None,
        };
        assert_eq!(names(&lines(&[loading()], 0)), ["Projects", "x"]);
        let failed = Source {
            error: Some("no database"),
            ..loading()
        };
        assert_eq!(names(&lines(&[failed], 0)), ["idle", "Projects", "x"]);
        assert!(lines(&[], 0).is_empty());
    }

    #[test]
    fn counts_leave_out_zeros() {
        let mut blocked = issue("x-2", "blocked", 0, 0, 100);
        blocked.priority = 1;
        let open = Snapshot::new(vec![issue("x-1", "open", 0, 0, 50), blocked], Vec::new());
        let line = summary(0, &source("x", &open), 400);
        assert_eq!(line.counts(), "1 ready · 1 blocked");
        assert_eq!(line.changed, "5 min ago");
        let done = Snapshot::new(vec![issue("x-1", "closed", 1, 2, 2)], Vec::new());
        assert_eq!(summary(0, &source("x", &done), 3).counts(), "No open tasks");
    }
}
