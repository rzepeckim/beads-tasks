//! Read-only access to beads through the `bd` command line tool.

use crate::model::{Issue, Snapshot};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// Applications started from Finder get a minimal PATH, so look in the usual places.
fn binary() -> PathBuf {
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
