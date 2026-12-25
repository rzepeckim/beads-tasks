//! Access to beads through the `bd` command line tool.

use crate::model::{Issue, Snapshot};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError, RwLock};
use std::time::SystemTime;

/// Picked in Settings; `None` looks in the usual places.
static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

pub fn set_binary(path: Option<PathBuf>) {
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = path;
}

/// Applications started from Finder get a minimal PATH, so look in the usual
/// places. A chosen file that is gone falls back to them as well.
pub fn binary() -> PathBuf {
    let chosen = CHOSEN.read().unwrap_or_else(PoisonError::into_inner);
    if let Some(path) = chosen.as_ref().filter(|p| p.is_file()) {
        return path.clone();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    [
        "/opt/homebrew/bin/bd".to_string(),
        "/usr/local/bin/bd".to_string(),
        format!("{home}/.local/bin/bd"),
        format!("{home}/go/bin/bd"),
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
    .unwrap_or_else(|| PathBuf::from("bd"))
}

/// The version line of a `bd` binary, or why it is not one.
pub fn version(binary: &Path) -> Result<String, String> {
    let output = Command::new(binary)
        .arg("version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Cannot run {}: {e}", binary.display()))?;
    version_line(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| format!("{} is not bd", binary.display()))
}

fn version_line(output: &str) -> Option<String> {
    let line = output.lines().next()?.trim();
    line.strip_prefix("bd version ")
        .map(|version| format!("bd {version}"))
}

fn run(project: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new(binary())
        .arg("-C")
        .arg(project)
        .args(["--readonly", "--sandbox"])
        .args(args)
        .output()
        .map_err(|e| format!("Cannot run bd: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

/// Runs one writing command. Commands are serialised so two quick edits cannot
/// collide on the database lock. Nothing is pushed to a remote.
pub fn write(project: &Path, args: &[String]) -> Result<String, String> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let output = Command::new(binary())
        .arg("-C")
        .arg(project)
        .arg("--sandbox")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Cannot run bd: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn parse_export(text: &str) -> Result<Vec<Issue>, String> {
    #[derive(Deserialize)]
    struct Kind {
        #[serde(rename = "_type", default)]
        kind: String,
    }
    let mut issues = Vec::new();
    for line in text.lines().filter(|l| l.starts_with('{')) {
        let kind: Kind = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if kind.kind.is_empty() || kind.kind == "issue" {
            issues.push(serde_json::from_str(line).map_err(|e| e.to_string())?);
        }
    }
    Ok(issues)
}

pub fn load(project: &Path) -> Result<Snapshot, String> {
    if !project.join(".beads").is_dir() {
        return Err("This folder has no .beads directory".into());
    }
    let issues = parse_export(&run(project, &["export"])?)?;

    #[derive(Deserialize)]
    struct Ready {
        id: String,
    }
    let ready = run(project, &["ready", "--limit", "0", "--json", "--brief"])?;
    let ready: Vec<Ready> = serde_json::from_str(&ready).map_err(|e| e.to_string())?;

    Ok(Snapshot::new(
        issues,
        ready.into_iter().map(|r| r.id).collect(),
    ))
}

/// Changes whenever `bd` writes. Reads rewrite the database journal, so the
/// database files themselves cannot be used for change detection.
pub fn stamp(project: &Path) -> Option<SystemTime> {
    project
        .join(".beads/last-touched")
        .metadata()
        .and_then(|m| m.modified())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_skips_non_issue_records() {
        let text = concat!(
            r#"{"_type":"issue","id":"x-1","title":"T","labels":["a"],"comments":[{"text":"c"}]}"#,
            "\n",
            r#"{"_type":"memory","key":"k"}"#,
            "\n",
        );
        let issues = parse_export(text).unwrap();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].comments[0].text, "c");
    }

    #[test]
    fn only_bd_reports_a_bd_version() {
        let line = version_line("bd version 1.3.2 (Homebrew)\nmore");
        assert_eq!(line.as_deref(), Some("bd 1.3.2 (Homebrew)"));
        assert_eq!(version_line("git version 2.50.1"), None);
        assert_eq!(version_line(""), None);
        assert!(version(Path::new("/nonexistent/bd")).is_err());
    }

    /// Writes to a scratch project only: `BEADS_SCRATCH=<dir> cargo test -- --ignored`.
    #[test]
    #[ignore = "writes to a scratch beads project"]
    fn edits_and_undo_round_trip_through_bd() {
        use crate::edit::{Change, Text};
        let dir = std::env::var("BEADS_SCRATCH").expect("BEADS_SCRATCH");
        let dir = Path::new(&dir);
        let args: Vec<String> = ["create", "--title=-round trip", "--silent"]
            .map(String::from)
            .to_vec();
        let id = write(dir, &args).unwrap();
        let current = || load(dir).unwrap().get(&id).unwrap().clone();
        let run = |change: &Change| {
            for command in change.commands(&current()) {
                write(dir, &command).unwrap();
            }
        };
        let start = current();
        for change in [
            Change::Title("Renamed".into()),
            Change::Text(Text::Description, "-dash\nsecond".into()),
            Change::Priority(0),
            Change::Kind("bug".into()),
            Change::Assignee("someone".into()),
            Change::Estimate(30),
            Change::Due("2027-02-01".into()),
            Change::Labels(vec!["sprint-s01".into(), "ui".into()]),
            Change::Status("in_progress".into(), String::new()),
            Change::Status("closed".into(), "-why".into()),
            Change::Status("open".into(), String::new()),
            Change::Defer("2027-03-01".into()),
            Change::Defer(String::new()),
        ] {
            let undo = change.inverse(&current());
            run(&change);
            assert!(change.commands(&current()).len() <= 1, "{change:?}");
            run(&undo);
            run(&change);
        }
        let end = current();
        assert_eq!(end.title, "Renamed");
        assert_eq!(end.description, "-dash\nsecond");
        assert_eq!((end.priority, end.status.as_str()), (0, "open"));
        assert_ne!(start.title, end.title);
        write(dir, &["delete".to_string(), id, "--force".to_string()]).unwrap();
    }

    /// Run with `BEADS_PROJECT=<dir> cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a real beads project"]
    fn loads_real_project() {
        let dir = std::env::var("BEADS_PROJECT").expect("BEADS_PROJECT");
        let start = std::time::Instant::now();
        let s = load(Path::new(&dir)).unwrap();
        for filter in crate::model::Filter::ALL {
            println!("{}: {}", filter.title(), s.count(filter, None));
        }
        println!(
            "sprints: {}, loaded in {:?}",
            s.sprints().len(),
            start.elapsed()
        );
    }
}
