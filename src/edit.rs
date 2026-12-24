//! Edits of a task: the `bd` commands they need and their effect in memory.

use crate::model::Issue;
use crate::time;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    Description,
    Design,
    Acceptance,
    Notes,
}

impl Text {
    pub const ALL: [Text; 4] = [
        Text::Description,
        Text::Design,
        Text::Acceptance,
        Text::Notes,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Text::Description => "Description",
            Text::Design => "Design",
            Text::Acceptance => "Acceptance criteria",
            Text::Notes => "Notes",
        }
    }

    pub fn flag(self) -> &'static str {
        match self {
            Text::Description => "description",
            Text::Design => "design",
            Text::Acceptance => "acceptance",
            Text::Notes => "notes",
        }
    }

    pub fn from_flag(flag: &str) -> Option<Text> {
        Text::ALL.into_iter().find(|t| t.flag() == flag)
    }

    pub fn of(self, issue: &Issue) -> &str {
        match self {
            Text::Description => &issue.description,
            Text::Design => &issue.design,
            Text::Acceptance => &issue.acceptance_criteria,
            Text::Notes => &issue.notes,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Title(String),
    Text(Text, String),
    /// New status and, when closing, the reason.
    Status(String, String),
    Priority(i64),
    Kind(String),
    Assignee(String),
    /// Minutes, zero for none.
    Estimate(i64),
    /// A date `bd` understands, empty for none.
    Due(String),
    Defer(String),
    /// The complete new set.
    Labels(Vec<String>),
}

fn command(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.to_string()).collect()
}

impl Change {
    /// Replaces the sprint labels and keeps every other label.
    pub fn sprint(issue: &Issue, sprint: Option<&str>) -> Change {
        let mut labels: Vec<String> = issue
            .labels
            .iter()
            .filter(|l| !l.starts_with("sprint-"))
            .cloned()
            .collect();
        labels.extend(sprint.map(str::to_string));
        Change::Labels(labels)
    }

    pub fn is_noop(&self, issue: &Issue) -> bool {
        match self {
            Change::Title(t) => t.trim().is_empty() || *t == issue.title,
            Change::Text(field, t) => t == field.of(issue),
            Change::Status(status, _) => *status == issue.status,
            Change::Priority(p) => *p == issue.priority,
            Change::Kind(k) => *k == issue.issue_type,
            Change::Assignee(a) => *a == issue.assignee,
            Change::Estimate(m) => *m == issue.estimated_minutes.unwrap_or(0),
            Change::Due(d) => *d == issue.due_at,
            Change::Defer(d) => *d == issue.defer_until,
            Change::Labels(labels) => {
                let mut new = labels.clone();
                let mut old = issue.labels.clone();
                new.sort();
                old.sort();
                new == old
            }
        }
    }

    /// `bd` argument lists, in the order they have to run. Values are passed as
    /// `--flag=value` so that text starting with a dash stays a value.
    pub fn commands(&self, issue: &Issue) -> Vec<Vec<String>> {
        if self.is_noop(issue) {
            return Vec::new();
        }
        let id = issue.id.as_str();
        let update = |flag: String| command(&["update", id, &flag]);
        match self {
            Change::Title(t) => vec![update(format!("--title={t}"))],
            Change::Text(field, t) => {
                let mut args = update(format!("--{}={t}", field.flag()));
                if *field == Text::Description && t.is_empty() {
                    args.push("--allow-empty-description".into());
                }
                vec![args]
            }
            Change::Status(status, reason) => {
                if status == "closed" {
                    let mut args = command(&["close", id]);
                    if !reason.is_empty() {
                        args.push(format!("--reason={reason}"));
                    }
                    // `bd` refuses to close a task assigned to somebody else;
                    // the confirmation dialog names them first.
                    if !issue.assignee.is_empty() {
                        args.push("--force".into());
                    }
                    return vec![args];
                }
                if status == "deferred" {
                    return vec![command(&["defer", id])];
                }
                let mut all = Vec::new();
                // Leaving these states has its own command, which lands on "open".
                let left = match issue.status.as_str() {
                    "closed" => Some("reopen"),
                    "deferred" => Some("undefer"),
                    _ => None,
                };
                if let Some(verb) = left {
                    all.push(command(&[verb, id]));
                }
                if left.is_none() || status != "open" {
                    all.push(update(format!("--status={status}")));
                }
                all
            }
            Change::Priority(p) => vec![update(format!("--priority={p}"))],
            Change::Kind(k) => vec![update(format!("--type={k}"))],
            Change::Assignee(a) => {
                let mut args = update(format!("--assignee={a}"));
                // The caller has asked before taking over somebody's claim.
                if issue.is_claimed() {
                    args.push("--force".into());
                }
                vec![args]
            }
            Change::Estimate(m) => vec![update(format!("--estimate={m}"))],
            Change::Due(d) => vec![update(format!("--due={d}"))],
            Change::Defer(d) if d.is_empty() && issue.status == "deferred" => {
                vec![command(&["undefer", id])]
            }
            Change::Defer(d) if d.is_empty() => vec![update("--defer=".into())],
            Change::Defer(d) => vec![command(&["defer", id, &format!("--until={d}")])],
            Change::Labels(labels) => {
                let mut args = command(&["update", id]);
                for gone in issue.labels.iter().filter(|l| !labels.contains(l)) {
                    args.push(format!("--remove-label={gone}"));
                }
                for new in labels.iter().filter(|l| !issue.labels.contains(l)) {
                    args.push(format!("--add-label={new}"));
                }
                vec![args]
            }
        }
    }

    /// One line for the activity log: what differs from the task as it is.
    pub fn describe(&self, issue: &Issue) -> String {
        let or_none = |s: &str| {
            if s.is_empty() {
                "none".to_string()
            } else {
                s.to_string()
            }
        };
        let day = |s: &str| or_none(&s.chars().take(10).collect::<String>());
        match self {
            Change::Title(t) => format!("Renamed from “{}” to “{t}”", issue.title),
            Change::Text(field, _) => format!("Edited {}", field.title().to_lowercase()),
            Change::Status(status, _) => format!(
                "Status {} → {}",
                issue.status.replace('_', " "),
                status.replace('_', " ")
            ),
            Change::Priority(p) => format!("Priority P{} → P{p}", issue.priority),
            Change::Kind(k) => format!("Type {} → {k}", issue.issue_type),
            Change::Assignee(a) => {
                format!("Assignee {} → {}", or_none(&issue.assignee), or_none(a))
            }
            Change::Estimate(m) => format!(
                "Estimate {} → {m} min",
                issue.estimated_minutes.unwrap_or(0)
            ),
            Change::Due(d) => format!("Due date {} → {}", day(&issue.due_at), day(d)),
            Change::Defer(d) => {
                format!("Deferred until {} → {}", day(&issue.defer_until), day(d))
            }
            Change::Labels(labels) => format!(
                "Labels {} → {}",
                or_none(&issue.labels.join(", ")),
                or_none(&labels.join(", "))
            ),
        }
    }

    /// The change that restores the task as it is now.
    pub fn inverse(&self, issue: &Issue) -> Change {
        match self {
            Change::Title(_) => Change::Title(issue.title.clone()),
            Change::Text(field, _) => Change::Text(*field, field.of(issue).to_string()),
            Change::Status(..) => Change::Status(issue.status.clone(), issue.close_reason.clone()),
            Change::Priority(_) => Change::Priority(issue.priority),
            Change::Kind(_) => Change::Kind(issue.issue_type.clone()),
            Change::Assignee(_) => Change::Assignee(issue.assignee.clone()),
            Change::Estimate(_) => Change::Estimate(issue.estimated_minutes.unwrap_or(0)),
            Change::Due(_) => Change::Due(issue.due_at.clone()),
            Change::Defer(_) => Change::Defer(issue.defer_until.clone()),
            Change::Labels(_) => Change::Labels(issue.labels.clone()),
        }
    }

    /// Shows the result at once; the reload after `bd` finishes has the last word.
    pub fn apply(&self, issue: &mut Issue, now: i64) {
        let stamp = time::format(now);
        match self {
            Change::Title(t) => issue.title = t.clone(),
            Change::Text(field, t) => {
                let target = match field {
                    Text::Description => &mut issue.description,
                    Text::Design => &mut issue.design,
                    Text::Acceptance => &mut issue.acceptance_criteria,
                    Text::Notes => &mut issue.notes,
                };
                *target = t.clone();
            }
            Change::Status(status, reason) => {
                issue.status = status.clone();
                if status == "closed" {
                    issue.closed_at = stamp.clone();
                    issue.close_reason = reason.clone();
                } else {
                    issue.closed_at.clear();
                    issue.close_reason.clear();
                }
                if status == "in_progress" && issue.started_at.is_empty() {
                    issue.started_at = stamp.clone();
                }
            }
            Change::Priority(p) => issue.priority = *p,
            Change::Kind(k) => issue.issue_type = k.clone(),
            Change::Assignee(a) => issue.assignee = a.clone(),
            Change::Estimate(m) => issue.estimated_minutes = Some(*m),
            Change::Due(d) => issue.due_at = d.clone(),
            Change::Defer(d) => {
                issue.defer_until = d.clone();
                if !d.is_empty() {
                    issue.status = "deferred".into();
                } else if issue.status == "deferred" {
                    issue.status = "open".into();
                }
            }
            Change::Labels(labels) => issue.labels = labels.clone(),
        }
        issue.updated_at = stamp;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(status: &str) -> Issue {
        Issue {
            id: "x-1".into(),
            title: "Old".into(),
            status: status.into(),
            labels: vec!["ui".into(), "sprint-s01".into()],
            priority: 2,
            ..Issue::default()
        }
    }

    fn flat(change: Change, issue: &Issue) -> Vec<String> {
        change.commands(issue).iter().map(|c| c.join(" ")).collect()
    }

    #[test]
    fn status_uses_the_matching_command() {
        let to = |s: &str| Change::Status(s.into(), String::new());
        assert_eq!(flat(to("closed"), &task("open")), ["close x-1"]);
        assert_eq!(flat(to("open"), &task("closed")), ["reopen x-1"]);
        assert_eq!(
            flat(to("in_progress"), &task("deferred")),
            ["undefer x-1", "update x-1 --status=in_progress"]
        );
        assert_eq!(flat(to("deferred"), &task("open")), ["defer x-1"]);
        assert!(flat(to("open"), &task("open")).is_empty());
    }

    #[test]
    fn sprint_change_touches_only_sprint_labels() {
        let issue = task("open");
        let change = Change::sprint(&issue, Some("sprint-s02"));
        assert_eq!(
            flat(change, &issue),
            ["update x-1 --remove-label=sprint-s01 --add-label=sprint-s02"]
        );
    }

    #[test]
    fn inverse_restores_the_task() {
        let before = task("open");
        for change in [
            Change::Title("-new".into()),
            Change::Priority(0),
            Change::Status("closed".into(), "done".into()),
            Change::Text(Text::Notes, "n".into()),
            Change::sprint(&before, None),
        ] {
            let undo = change.inverse(&before);
            let mut issue = before.clone();
            change.apply(&mut issue, 60);
            undo.apply(&mut issue, 120);
            issue.updated_at = before.updated_at.clone();
            assert_eq!(format!("{issue:?}"), format!("{before:?}"), "{change:?}");
        }
    }
}
