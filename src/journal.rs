//! What changed and when: edits made in the app are written to a local log,
//! everything else is read off the timestamps of the tasks.

use crate::model::{EventKind, Snapshot, timeline};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

/// Older lines of the log are dropped once it grows past this.
const KEPT: usize = 2000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub at: i64,
    pub project: String,
    pub id: String,
    pub title: String,
    pub what: String,
    /// Made in this app, as opposed to seen in the project data.
    #[serde(default)]
    pub manual: bool,
}

pub fn append(file: &Path, entries: &[Entry]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut log = OpenOptions::new().create(true).append(true).open(file)?;
    for entry in entries {
        writeln!(log, "{}", serde_json::to_string(entry)?)?;
    }
    let all = load(file);
    if all.len() > KEPT * 2 {
        let lines: String = all[all.len() - KEPT..]
            .iter()
            .filter_map(|e| serde_json::to_string(e).ok())
            .map(|line| line + "\n")
            .collect();
        fs::write(file, lines)?;
    }
    Ok(())
}

/// Oldest first; lines that cannot be read are skipped.
pub fn load(file: &Path) -> Vec<Entry> {
    fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// Events recorded by `bd` itself for every task of a project.
pub fn from_project(project: &str, snapshot: &Snapshot) -> Vec<Entry> {
    let mut entries = Vec::new();
    for issue in &snapshot.issues {
        for event in timeline(issue) {
            let what = match event.kind {
                EventKind::Created => "Created".to_string(),
                EventKind::Started => "Started".to_string(),
                EventKind::Comment => {
                    let line = event.text.lines().next().unwrap_or("");
                    format!("Comment: {line}")
                }
                EventKind::Updated => "Updated".to_string(),
                EventKind::Closed => "Closed".to_string(),
                // Plans for the future are not changes.
                EventKind::Deferred | EventKind::Due => continue,
            };
            entries.push(Entry {
                at: event.at,
                project: project.to_string(),
                id: issue.id.clone(),
                title: issue.title.clone(),
                what,
                manual: false,
            });
        }
    }
    entries
}

/// Both sources, newest first, narrowed by origin and search text.
pub fn merged(project: Vec<Entry>, own: Vec<Entry>, only_manual: bool, search: &str) -> Vec<Entry> {
    let search = search.trim().to_lowercase();
    let mut all: Vec<Entry> = own
        .into_iter()
        .chain(project.into_iter().filter(|_| !only_manual))
        .filter(|e| {
            search.is_empty()
                || [&e.id, &e.title, &e.what, &e.project]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&search))
        })
        .collect();
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Issue;

    fn entry(at: i64, what: &str, manual: bool) -> Entry {
        Entry {
            at,
            project: "demo".into(),
            id: "x-1".into(),
            title: "Task".into(),
            what: what.into(),
            manual,
        }
    }

    #[test]
    fn log_survives_a_round_trip_and_bad_lines() {
        let file = std::env::temp_dir().join(format!("journal-{}.jsonl", std::process::id()));
        let _ = fs::remove_file(&file);
        append(&file, &[entry(1, "Renamed", true)]).unwrap();
        fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap()
            .write_all(b"not json\n")
            .unwrap();
        append(&file, &[entry(2, "Closed", true)]).unwrap();
        let read = load(&file);
        fs::remove_file(&file).unwrap();
        assert_eq!(read, [entry(1, "Renamed", true), entry(2, "Closed", true)]);
    }

    #[test]
    fn merged_is_newest_first_and_can_show_own_changes_only() {
        let project = vec![entry(5, "Created", false), entry(20, "Closed", false)];
        let own = vec![entry(10, "Priority P2 to P1", true)];
        let all = merged(project.clone(), own.clone(), false, "");
        assert_eq!(all.iter().map(|e| e.at).collect::<Vec<_>>(), [20, 10, 5]);
        assert_eq!(merged(project.clone(), own.clone(), true, ""), own);
        assert_eq!(merged(project, own, false, "priority").len(), 1);
    }

    #[test]
    fn project_events_come_from_timestamps() {
        let snapshot = Snapshot::new(
            vec![Issue {
                id: "x-1".into(),
                title: "Task".into(),
                status: "closed".into(),
                created_at: "2026-01-01T10:00:00Z".into(),
                closed_at: "2026-01-02T10:00:00Z".into(),
                updated_at: "2026-01-02T10:00:00Z".into(),
                ..Issue::default()
            }],
            Vec::new(),
        );
        let what: Vec<String> = from_project("demo", &snapshot)
            .into_iter()
            .map(|e| e.what)
            .collect();
        assert_eq!(what, ["Created", "Closed"]);
    }
}
