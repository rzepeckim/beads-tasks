//! Plain data model of a beads project. No UI code here.

use crate::time;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Dependency {
    pub issue_id: String,
    pub depends_on_id: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Comment {
    pub author: String,
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Issue {
    pub id: String,
    pub title: String,
    pub description: String,
    pub design: String,
    pub acceptance_criteria: String,
    pub notes: String,
    pub status: String,
    pub priority: i64,
    pub issue_type: String,
    pub assignee: String,
    pub owner: String,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
    pub started_at: String,
    pub closed_at: String,
    pub close_reason: String,
    pub defer_until: String,
    pub due_at: String,
    pub estimated_minutes: Option<i64>,
    pub labels: Vec<String>,
    pub dependencies: Vec<Dependency>,
    pub comments: Vec<Comment>,
}

impl Issue {
    /// Somebody is working on it under their own name.
    pub fn is_claimed(&self) -> bool {
        self.status == "in_progress" && !self.assignee.is_empty()
    }

    /// Seconds spent: still running for work in progress, final once closed.
    pub fn elapsed(&self, now: i64) -> Option<i64> {
        let started = time::parse(&self.started_at)?;
        let end = match self.status.as_str() {
            "in_progress" => now,
            "closed" => time::parse(&self.closed_at)?,
            _ => return None,
        };
        Some((end - started).max(0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Queue,
    InProgress,
    ToDo,
    Blocked,
    Deferred,
    Done,
    All,
}

impl Filter {
    pub const ALL: [Filter; 7] = [
        Filter::Queue,
        Filter::InProgress,
        Filter::ToDo,
        Filter::Blocked,
        Filter::Deferred,
        Filter::Done,
        Filter::All,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Filter::Queue => "Queue",
            Filter::InProgress => "In progress",
            Filter::ToDo => "To do",
            Filter::Blocked => "Blocked",
            Filter::Deferred => "Deferred",
            Filter::Done => "Done",
            Filter::All => "All",
        }
    }
}

/// Position of a task in a chain of `blocks` dependencies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub step: usize,
    pub of: usize,
    /// Keeps the members of one chain together.
    chain: usize,
}

/// A visible line of the task table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Section(&'static str, usize),
    Issue(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SprintState {
    Done,
    Active,
    Queued,
    Deferred,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sprint {
    pub label: String,
    pub total: usize,
    pub done: usize,
    pub in_progress: usize,
    pub deferred: usize,
}

impl Sprint {
    pub fn state(&self) -> SprintState {
        let remaining = self.total - self.done - self.deferred;
        if self.done == self.total {
            SprintState::Done
        } else if self.in_progress > 0 || (remaining > 0 && self.done > 0) {
            SprintState::Active
        } else if remaining > 0 {
            SprintState::Queued
        } else {
            SprintState::Deferred
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Figures {
    pub done: usize,
    pub in_progress: usize,
    pub to_do: usize,
    pub blocked: usize,
    pub deferred: usize,
    /// Running time of the oldest task in progress.
    pub longest: Option<i64>,
}

/// One point in the history of a task.
#[derive(Debug, PartialEq)]
pub struct Event {
    pub kind: EventKind,
    pub at: i64,
    pub iso: String,
    /// Who did it, when `bd` records that.
    pub author: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Created,
    Started,
    Comment,
    Updated,
    Closed,
    Deferred,
    Due,
}

/// History in time order, including the dates still ahead.
pub fn timeline(issue: &Issue) -> Vec<Event> {
    let mut events = Vec::new();
    let mut push = |kind, iso: &str, author: &str, text: &str| {
        if let Some(at) = time::parse(iso) {
            events.push(Event {
                kind,
                at,
                iso: iso.to_string(),
                author: author.to_string(),
                text: text.to_string(),
            });
        }
    };
    push(EventKind::Created, &issue.created_at, &issue.created_by, "");
    push(EventKind::Started, &issue.started_at, &issue.assignee, "");
    for c in &issue.comments {
        push(EventKind::Comment, &c.created_at, &c.author, &c.text);
    }
    push(EventKind::Closed, &issue.closed_at, "", &issue.close_reason);
    push(EventKind::Deferred, &issue.defer_until, "", "");
    push(EventKind::Due, &issue.due_at, "", "");
    // An update that only reflects one of the events above says nothing new.
    if let Some(at) = time::parse(&issue.updated_at)
        && events.iter().all(|e| (e.at - at).abs() > 60)
    {
        events.push(Event {
            kind: EventKind::Updated,
            at,
            iso: issue.updated_at.clone(),
            author: String::new(),
            text: String::new(),
        });
    }
    events.sort_by_key(|e| e.at);
    events
}

pub struct Snapshot {
    pub issues: Vec<Issue>,
    by_id: HashMap<String, usize>,
    /// 1-based position in the `bd ready` order.
    queue: HashMap<String, usize>,
    blocked: HashSet<String>,
    /// Only tasks whose order is fixed by a dependency have an entry.
    steps: HashMap<String, Step>,
    /// Reverse edges: target id -> (source id, dependency kind).
    dependents: HashMap<String, Vec<(String, String)>>,
}

impl Snapshot {
    pub fn new(issues: Vec<Issue>, ready: Vec<String>) -> Self {
        let by_id: HashMap<_, _> = issues
            .iter()
            .enumerate()
            .map(|(i, issue)| (issue.id.clone(), i))
            .collect();
        let queue = ready
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id, i + 1))
            .collect();
        // Everything that cannot go on, whatever its status.
        let mut held = Vec::new();
        let mut dependents: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for issue in &issues {
            for dep in &issue.dependencies {
                dependents
                    .entry(dep.depends_on_id.clone())
                    .or_default()
                    .push((issue.id.clone(), dep.kind.clone()));
                let open_blocker = dep.kind == "blocks"
                    && by_id
                        .get(&dep.depends_on_id)
                        .is_some_and(|&i| issues[i].status != "closed");
                if open_blocker && issue.status != "closed" {
                    held.push(issue.id.as_str());
                }
            }
            if issue.status == "blocked" {
                held.push(issue.id.as_str());
            }
        }
        // `bd ready` also leaves out everything below a blocked parent.
        let mut seen: HashSet<&str> = held.iter().copied().collect();
        while let Some(id) = held.pop() {
            for (child, kind) in dependents.get(id).into_iter().flatten() {
                if kind == "parent-child"
                    && let Some(&i) = by_id.get(child)
                    && seen.insert(&issues[i].id)
                {
                    held.push(&issues[i].id);
                }
            }
        }
        let blocked = seen
            .into_iter()
            .filter(|id| matches!(issues[by_id[*id]].status.as_str(), "open" | "blocked"))
            .map(String::from)
            .collect();
        let steps = chains(&issues, &by_id, &queue);
        Snapshot {
            issues,
            by_id,
            queue,
            steps,
            blocked,
            dependents,
        }
    }

    pub fn get(&self, id: &str) -> Option<&Issue> {
        self.by_id.get(id).map(|&i| &self.issues[i])
    }

    /// Unfinished tasks this one has to wait for.
    pub fn blockers<'a>(&'a self, issue: &'a Issue) -> impl Iterator<Item = &'a Issue> {
        issue
            .dependencies
            .iter()
            .filter(|d| d.kind == "blocks")
            .filter_map(|d| self.get(&d.depends_on_id))
            .filter(|i| i.status != "closed")
    }

    /// The nearest blocked parent, for a task that waits only because of it.
    pub fn blocked_parent(&self, issue: &Issue) -> Option<&Issue> {
        issue
            .dependencies
            .iter()
            .filter(|d| d.kind == "parent-child")
            .filter_map(|d| self.get(&d.depends_on_id))
            .find(|p| self.is_blocked(&p.id) || self.blockers(p).next().is_some())
    }

    pub fn queue_position(&self, id: &str) -> Option<usize> {
        self.queue.get(id).copied()
    }

    pub fn step(&self, id: &str) -> Option<Step> {
        self.steps.get(id).copied()
    }

    pub fn is_blocked(&self, id: &str) -> bool {
        self.blocked.contains(id)
    }

    pub fn dependents(&self, id: &str) -> &[(String, String)] {
        self.dependents.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn matches(&self, issue: &Issue, filter: Filter) -> bool {
        match filter {
            // Work in progress, ordered chains (blocked members included) and ready work.
            Filter::Queue => {
                issue.status == "in_progress"
                    || self.queue.contains_key(&issue.id)
                    || self.steps.contains_key(&issue.id)
            }
            Filter::InProgress => issue.status == "in_progress",
            // Still to happen and free to start.
            Filter::ToDo => {
                !matches!(issue.status.as_str(), "closed" | "in_progress" | "deferred")
                    && !self.is_blocked(&issue.id)
            }
            Filter::Blocked => self.is_blocked(&issue.id),
            Filter::Deferred => issue.status == "deferred",
            Filter::Done => issue.status == "closed",
            Filter::All => true,
        }
    }

    fn in_sprint(issue: &Issue, sprint: Option<&str>) -> bool {
        sprint.is_none_or(|s| issue.labels.iter().any(|l| l == s))
    }

    /// The newest sprint a task belongs to.
    pub fn sprint_label(issue: &Issue) -> Option<&str> {
        issue
            .labels
            .iter()
            .filter(|l| l.starts_with("sprint-"))
            .max_by_key(|l| sprint_key(l))
            .map(String::as_str)
    }

    pub fn count(&self, filter: Filter, sprint: Option<&str>) -> usize {
        self.issues
            .iter()
            .filter(|i| Self::in_sprint(i, sprint) && self.matches(i, filter))
            .count()
    }

    /// Indices of visible issues in the default order of the filter.
    fn indices(&self, filter: Filter, sprint: Option<&str>, search: &str) -> Vec<usize> {
        let needle = search.trim().to_lowercase();
        let mut rows: Vec<usize> = (0..self.issues.len())
            .filter(|&i| {
                let issue = &self.issues[i];
                Self::in_sprint(issue, sprint)
                    && self.matches(issue, filter)
                    && (needle.is_empty() || contains(issue, &needle))
            })
            .collect();
        rows.sort_by(|&a, &b| {
            let (a, b) = (&self.issues[a], &self.issues[b]);
            match filter {
                Filter::Done => b.closed_at.cmp(&a.closed_at),
                _ => a
                    .priority
                    .cmp(&b.priority)
                    .then_with(|| b.updated_at.cmp(&a.updated_at)),
            }
        });
        rows
    }

    /// Table lines. The queue is split into sections, other filters are flat.
    pub fn rows(&self, filter: Filter, sprint: Option<&str>, search: &str) -> Vec<Row> {
        let indices = self.indices(filter, sprint, search);
        if filter != Filter::Queue {
            return indices.into_iter().map(Row::Issue).collect();
        }
        let (mut active, mut ordered, mut ready) = (Vec::new(), Vec::new(), Vec::new());
        for i in indices {
            let issue = &self.issues[i];
            if issue.status == "in_progress" {
                active.push(i);
            } else if self.steps.contains_key(&issue.id) {
                ordered.push(i);
            } else {
                ready.push(i);
            }
        }
        ordered.sort_by_key(|&i| {
            let id = &self.issues[i].id;
            let step = self.steps[id];
            (step.chain, step.step, id.clone())
        });
        ready.sort_by_key(|&i| self.queue_position(&self.issues[i].id));
        let mut rows = Vec::new();
        for (title, list) in [
            ("In progress", active),
            ("Set order", ordered),
            ("Ready, no set order", ready),
        ] {
            if !list.is_empty() {
                rows.push(Row::Section(title, list.len()));
                rows.extend(list.into_iter().map(Row::Issue));
            }
        }
        rows
    }

    /// Work in progress, the longest running first.
    pub fn in_progress(&self, sprint: Option<&str>) -> Vec<&Issue> {
        let mut list: Vec<&Issue> = self
            .issues
            .iter()
            .filter(|i| i.status == "in_progress" && Self::in_sprint(i, sprint))
            .collect();
        list.sort_by_key(|i| time::parse(&i.started_at).unwrap_or(i64::MAX));
        list
    }

    /// Tasks that are neither finished nor put aside.
    pub fn unfinished(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| !matches!(i.status.as_str(), "closed" | "deferred"))
            .count()
    }

    /// Figures for the header above the list.
    pub fn figures(&self, sprint: Option<&str>, now: i64) -> Figures {
        let count = |filter| self.count(filter, sprint);
        let active = self.in_progress(sprint);
        let blocked = count(Filter::Blocked);
        let done = count(Filter::Done);
        let deferred = count(Filter::Deferred);
        Figures {
            done,
            in_progress: active.len(),
            to_do: count(Filter::ToDo),
            blocked,
            deferred,
            longest: active.first().and_then(|i| i.elapsed(now)),
        }
    }

    /// Replaces one task after an edit and rebuilds what depends on it.
    pub fn edit(&mut self, id: &str, change: impl FnOnce(&mut Issue)) {
        let Some(&index) = self.by_id.get(id) else {
            return;
        };
        let mut issues = std::mem::take(&mut self.issues);
        change(&mut issues[index]);
        let mut ready: Vec<_> = std::mem::take(&mut self.queue).into_iter().collect();
        ready.sort_by_key(|&(_, position)| position);
        *self = Snapshot::new(issues, ready.into_iter().map(|(id, _)| id).collect());
    }

    /// The `sprint-` labels of a task without the prefix.
    pub fn sprint_names(issue: &Issue) -> String {
        let names: Vec<&str> = issue
            .labels
            .iter()
            .filter_map(|l| l.strip_prefix("sprint-"))
            .collect();
        names.join(", ")
    }

    /// Orders issue indices by a table column.
    pub fn sort(&self, rows: &mut [usize], column: &str, ascending: bool, now: i64) {
        rows.sort_by(|&a, &b| {
            let (a, b) = (&self.issues[a], &self.issues[b]);
            let step = |i: &Issue| self.step(&i.id).map_or(usize::MAX, |s| s.step);
            let order = match column {
                "queue" => step(a).cmp(&step(b)),
                "status" => a.status.cmp(&b.status),
                "id" => a.id.cmp(&b.id),
                "title" => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                "priority" => a.priority.cmp(&b.priority),
                "sprint" => Self::sprint_names(a).cmp(&Self::sprint_names(b)),
                "started" => a.started_at.cmp(&b.started_at),
                "elapsed" => a.elapsed(now).cmp(&b.elapsed(now)),
                _ => a.updated_at.cmp(&b.updated_at),
            };
            if ascending { order } else { order.reverse() }
        });
    }

    /// Sprints, newest first.
    pub fn sprints(&self) -> Vec<Sprint> {
        let mut map: BTreeMap<&str, Sprint> = BTreeMap::new();
        for issue in &self.issues {
            for label in issue.labels.iter().filter(|l| l.starts_with("sprint-")) {
                let sprint = map.entry(label).or_insert_with(|| Sprint {
                    label: label.clone(),
                    ..Sprint::default()
                });
                sprint.total += 1;
                match issue.status.as_str() {
                    "closed" => sprint.done += 1,
                    "in_progress" => sprint.in_progress += 1,
                    "deferred" => sprint.deferred += 1,
                    _ => {}
                }
            }
        }
        let mut list: Vec<_> = map.into_values().collect();
        list.sort_by_key(|s| std::cmp::Reverse(sprint_key(&s.label)));
        list
    }
}

/// Groups unfinished, not deferred tasks linked by `blocks` into chains and
/// numbers each task by the longest run of blockers in front of it.
fn chains(
    issues: &[Issue],
    by_id: &HashMap<String, usize>,
    queue: &HashMap<String, usize>,
) -> HashMap<String, Step> {
    let live = |i: usize| !matches!(issues[i].status.as_str(), "closed" | "deferred");
    let mut blockers = vec![Vec::new(); issues.len()];
    let mut neighbours = vec![Vec::new(); issues.len()];
    for (i, issue) in issues.iter().enumerate() {
        for dep in issue.dependencies.iter().filter(|d| d.kind == "blocks") {
            if let Some(&target) = by_id.get(&dep.depends_on_id)
                && live(i)
                && live(target)
            {
                blockers[i].push(target);
                neighbours[i].push(target);
                neighbours[target].push(i);
            }
        }
    }

    // Longest path by relaxation; the pass limit makes a dependency cycle harmless.
    let mut depth = vec![1usize; issues.len()];
    for _ in 0..issues.len() {
        let mut changed = false;
        for i in 0..issues.len() {
            let wanted = blockers[i].iter().map(|&b| depth[b] + 1).max().unwrap_or(1);
            if wanted > depth[i] && wanted <= issues.len() {
                depth[i] = wanted;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut seen = vec![false; issues.len()];
    let mut components = Vec::new();
    for start in 0..issues.len() {
        if seen[start] || neighbours[start].is_empty() {
            continue;
        }
        seen[start] = true;
        let mut members = vec![start];
        let mut next = 0;
        while next < members.len() {
            for &n in &neighbours[members[next]] {
                if !seen[n] {
                    seen[n] = true;
                    members.push(n);
                }
            }
            next += 1;
        }
        components.push(members);
    }
    // Chains that can be started soonest come first.
    components.sort_by_key(|members| {
        members
            .iter()
            .map(|&i| {
                let position = queue.get(&issues[i].id).copied().unwrap_or(usize::MAX);
                (position, issues[i].id.as_str())
            })
            .min()
    });

    let mut steps = HashMap::new();
    for (chain, members) in components.iter().enumerate() {
        let of = members.iter().map(|&i| depth[i]).max().unwrap_or(1);
        for &i in members {
            let step = Step {
                step: depth[i],
                of,
                chain,
            };
            steps.insert(issues[i].id.clone(), step);
        }
    }
    steps
}

/// `sprint-sNN` is the current series and sorts above the older `sprint-N`.
fn sprint_key(label: &str) -> (bool, u64) {
    let rest = label.trim_start_matches("sprint-");
    let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
    (rest.starts_with('s'), digits.parse().unwrap_or(0))
}

fn contains(issue: &Issue, needle: &str) -> bool {
    [
        &issue.id,
        &issue.title,
        &issue.description,
        &issue.notes,
        &issue.acceptance_criteria,
    ]
    .into_iter()
    .chain(issue.labels.iter())
    .any(|field| field.to_lowercase().contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(id: &str, status: &str, labels: &[&str], blocked_by: Option<&str>) -> Issue {
        Issue {
            id: id.into(),
            title: format!("Title {id}"),
            status: status.into(),
            labels: labels.iter().map(|l| l.to_string()).collect(),
            dependencies: blocked_by
                .map(|target| Dependency {
                    issue_id: id.into(),
                    depends_on_id: target.into(),
                    kind: "blocks".into(),
                })
                .into_iter()
                .collect(),
            ..Issue::default()
        }
    }

    fn sample() -> Snapshot {
        Snapshot::new(
            vec![
                issue("a", "open", &["sprint-s02"], None),
                issue("b", "open", &["sprint-9"], Some("a")),
                issue("c", "in_progress", &["sprint-s10"], None),
                issue("d", "closed", &["sprint-s02"], None),
                issue("e", "open", &[], Some("d")),
            ],
            vec!["e".into(), "a".into()],
        )
    }

    fn lines(s: &Snapshot, rows: Vec<Row>) -> Vec<&str> {
        rows.into_iter()
            .map(|row| match row {
                Row::Section(title, _) => title,
                Row::Issue(i) => s.issues[i].id.as_str(),
            })
            .collect()
    }

    #[test]
    fn queue_separates_work_in_progress_chains_and_unordered_work() {
        let s = sample();
        assert_eq!(
            lines(&s, s.rows(Filter::Queue, None, "")),
            [
                "In progress",
                "c",
                "Set order",
                "a",
                "b",
                "Ready, no set order",
                "e"
            ]
        );
    }

    #[test]
    fn only_tasks_linked_by_open_blockers_are_numbered() {
        let s = sample();
        let step = |id| s.step(id).map(|x| (x.step, x.of));
        assert_eq!(step("a"), Some((1, 2)));
        assert_eq!(step("b"), Some((2, 2)));
        // Its blocker is closed, so no order is left.
        assert_eq!(step("e"), None);
        assert_eq!(step("c"), None);
    }

    #[test]
    fn dependency_cycle_does_not_hang() {
        let s = Snapshot::new(
            vec![
                issue("x", "open", &[], Some("y")),
                issue("y", "open", &[], Some("x")),
            ],
            Vec::new(),
        );
        assert!(s.step("x").is_some());
    }

    #[test]
    fn elapsed_runs_until_close_or_now() {
        let mut task = issue("t", "in_progress", &[], None);
        task.started_at = "1970-01-01T00:01:00Z".into();
        assert_eq!(task.elapsed(300), Some(240));
        task.status = "closed".into();
        task.closed_at = "1970-01-01T00:03:00Z".into();
        assert_eq!(task.elapsed(300), Some(120));
        task.status = "open".into();
        assert_eq!(task.elapsed(300), None);
    }

    #[test]
    fn figures_split_the_work() {
        let mut running = issue("a", "in_progress", &["sprint-s01"], None);
        running.started_at = "1970-01-01T00:00:00Z".into();
        let mut s = Snapshot::new(
            vec![
                running,
                issue("b", "closed", &["sprint-s02"], None),
                issue("c", "open", &[], None),
                issue("d", "deferred", &[], None),
                issue("e", "open", &[], Some("c")),
            ],
            Vec::new(),
        );
        let f = s.figures(None, 600);
        assert_eq!(
            (f.done, f.in_progress, f.to_do, f.blocked, f.deferred),
            (1, 1, 1, 1, 1)
        );
        assert_eq!(f.longest, Some(600));
        assert_eq!(s.unfinished(), 3);
        // Each tile lists exactly the tasks its figure counts.
        assert_eq!(s.count(Filter::InProgress, None), f.in_progress);
        assert_eq!(s.count(Filter::ToDo, None), f.to_do);

        // Closing the blocker frees the task behind it.
        s.edit("c", |i| i.status = "closed".into());
        assert!(!s.is_blocked("e"));
    }

    #[test]
    fn everything_below_a_blocked_parent_waits_too() {
        let below = |id: &str, parent: &str| {
            let mut child = issue(id, "open", &[], None);
            child.dependencies.push(Dependency {
                issue_id: id.into(),
                depends_on_id: parent.into(),
                kind: "parent-child".into(),
            });
            child
        };
        let mut s = Snapshot::new(
            vec![
                issue("first", "open", &[], None),
                issue("epic", "open", &[], Some("first")),
                below("child", "epic"),
                below("grandchild", "child"),
                below("free", "first"),
            ],
            vec!["first".into(), "free".into()],
        );
        let blocked = |s: &Snapshot| s.count(Filter::Blocked, None);
        assert!(s.is_blocked("grandchild") && !s.is_blocked("free"));
        assert_eq!((s.count(Filter::ToDo, None), blocked(&s)), (2, 3));
        let child = s.get("child").unwrap();
        assert_eq!(s.blocked_parent(child).unwrap().id, "epic");
        s.edit("first", |i| i.status = "closed".into());
        assert_eq!(blocked(&s), 0);
    }

    #[test]
    fn timeline_is_ordered_and_skips_redundant_updates() {
        let mut task = issue("t", "closed", &[], None);
        task.created_at = "2026-11-28T10:26:00Z".into();
        task.started_at = "2026-12-07T19:59:00Z".into();
        task.closed_at = "2026-12-07T20:04:00Z".into();
        task.updated_at = "2026-12-07T20:04:00Z".into();
        let kinds: Vec<_> = timeline(&task).iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            [EventKind::Created, EventKind::Started, EventKind::Closed]
        );
    }

    #[test]
    fn sorting_follows_the_column_and_direction() {
        let mut first = issue("b", "open", &["sprint-s02"], None);
        first.title = "alpha".into();
        let mut second = issue("a", "open", &["sprint-s01"], None);
        second.title = "Beta".into();
        let s = Snapshot::new(vec![first, second], Vec::new());
        let order = |column, ascending| {
            let mut rows = vec![0, 1];
            s.sort(&mut rows, column, ascending, 0);
            rows
        };
        assert_eq!(order("id", true), [1, 0]);
        assert_eq!(order("title", true), [0, 1]);
        assert_eq!(order("title", false), [1, 0]);
        assert_eq!(order("sprint", true), [1, 0]);
        assert_eq!(Snapshot::sprint_names(&s.issues[0]), "s02");
    }

    #[test]
    fn only_open_blockers_block() {
        let s = sample();
        assert!(s.is_blocked("b"));
        assert!(!s.is_blocked("e"));
        assert_eq!(s.dependents("a"), [("b".to_string(), "blocks".to_string())]);
    }

    #[test]
    fn sprints_are_newest_first_with_progress_and_state() {
        let sprints = sample().sprints();
        let summary: Vec<_> = sprints
            .iter()
            .map(|s| (s.label.as_str(), s.done, s.total, s.state()))
            .collect();
        assert_eq!(
            summary,
            [
                ("sprint-s10", 0, 1, SprintState::Active),
                ("sprint-s02", 1, 2, SprintState::Active),
                ("sprint-9", 0, 1, SprintState::Queued),
            ]
        );
    }

    #[test]
    fn sprint_and_search_narrow_rows() {
        let s = sample();
        assert_eq!(s.count(Filter::All, Some("sprint-s02")), 2);
        assert_eq!(lines(&s, s.rows(Filter::All, None, "TITLE B")), ["b"]);
    }
}
