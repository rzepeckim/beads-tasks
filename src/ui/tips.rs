//! What the pointer reveals: only what the screen does not already say.

use super::{choices, detail};
use crate::model::{Filter, Issue, Snapshot, Sprint};

/// What a state means, where its name alone does not tell.
pub fn meaning(filter: Filter) -> Option<&'static str> {
    match filter {
        Filter::Queue => Some("Running or ready to start"),
        Filter::ToDo => Some("Free to start"),
        Filter::Blocked => Some("Waiting for another task"),
        Filter::Deferred => Some("Put off until later"),
        Filter::InProgress | Filter::Done | Filter::All => None,
    }
}

/// A part of the progress bar: its size, its state and what that means.
pub fn part(filter: Filter, count: usize) -> String {
    let title = format!("{count} {}", filter.title().to_lowercase());
    match meaning(filter) {
        Some(meaning) => format!("{title}\n{meaning}"),
        None => title,
    }
}

pub fn sprint(sprint: &Sprint) -> String {
    let mut tip = format!("{} of {} done", sprint.done, sprint.total);
    for (count, name) in [
        (sprint.in_progress, "in progress"),
        (sprint.deferred, "deferred"),
    ] {
        if count > 0 {
            tip.push_str(&format!(", {count} {name}"));
        }
    }
    tip
}

fn blockers(snapshot: &Snapshot, issue: &Issue) -> Vec<String> {
    snapshot
        .blockers(issue)
        .map(|b| format!("{} {}", b.id, b.title))
        .collect()
}

/// The tip of a table cell. Cut off text needs none: the table expands it.
pub fn cell(column: &str, snapshot: &Snapshot, issue: &Issue) -> Option<String> {
    match column {
        "status" => {
            let blockers = blockers(snapshot, issue);
            Some(if !snapshot.is_blocked(&issue.id) {
                detail::status_name(&issue.status)
            } else if !blockers.is_empty() {
                format!("Blocked by\n{}", blockers.join("\n"))
            } else if let Some(parent) = snapshot.blocked_parent(issue) {
                format!("Its parent is blocked\n{} {}", parent.id, parent.title)
            } else {
                "Blocked".into()
            })
        }
        "queue" => snapshot
            .step(&issue.id)
            .map(|s| format!("Step {} of {}", s.step, s.of)),
        "priority" => usize::try_from(issue.priority)
            .ok()
            .and_then(|p| choices::PRIORITIES.get(p))
            .map(ToString::to_string),
        "started" if !issue.started_at.is_empty() => Some(detail::date_time(&issue.started_at)),
        "elapsed" if issue.started_at.is_empty() => None,
        "elapsed" => {
            let from = detail::date_time(&issue.started_at);
            match issue.status.as_str() {
                "in_progress" => Some(format!("In progress since {from}")),
                "closed" => Some(format!("{from} to {}", detail::date_time(&issue.closed_at))),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Dependency;

    fn issue(id: &str, status: &str) -> Issue {
        Issue {
            id: id.into(),
            title: format!("Title {id}"),
            status: status.into(),
            priority: 1,
            ..Issue::default()
        }
    }

    #[test]
    fn a_part_of_the_bar_names_its_state() {
        assert_eq!(
            part(Filter::Blocked, 4),
            "4 blocked\nWaiting for another task"
        );
        assert_eq!(part(Filter::Done, 10), "10 done");
    }

    #[test]
    fn a_locked_task_names_what_it_waits_for() {
        let mut waiting = issue("x-2", "open");
        waiting.dependencies = ["x-1", "x-0"]
            .map(|id| Dependency {
                depends_on_id: id.into(),
                kind: "blocks".into(),
                ..Dependency::default()
            })
            .to_vec();
        let all = vec![issue("x-0", "closed"), issue("x-1", "open"), waiting];
        let snapshot = Snapshot::new(all, vec!["x-1".into()]);
        let tip = |column, id| cell(column, &snapshot, snapshot.get(id).unwrap());
        assert_eq!(
            tip("status", "x-2").as_deref(),
            Some("Blocked by\nx-1 Title x-1")
        );
        assert_eq!(tip("status", "x-0").as_deref(), Some("Done"));
        assert_eq!(tip("queue", "x-2").as_deref(), Some("Step 2 of 2"));
        assert_eq!(tip("priority", "x-1").as_deref(), Some("P1 · High"));
        assert_eq!(tip("title", "x-1"), None);
        assert_eq!(tip("elapsed", "x-1"), None);
    }
}
