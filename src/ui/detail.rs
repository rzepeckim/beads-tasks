//! Rich text for the inspector pane.

use crate::model::{Issue, Snapshot};
use crate::time;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSFontWeightBold, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSLinkAttributeName, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName,
};
use objc2_foundation::{
    NSDate, NSDateFormatter, NSDictionary, NSMutableAttributedString, NSString,
};

pub const LINK_PREFIX: &str = "bead:";

struct Doc(Retained<NSMutableAttributedString>);

impl Doc {
    fn new() -> Self {
        Doc(NSMutableAttributedString::new())
    }

    fn push(&self, text: &str, font: &NSFont, color: &NSColor, spacing: f64, link: Option<&str>) {
        let style = NSMutableParagraphStyle::new();
        style.setParagraphSpacing(spacing);
        style.setLineSpacing(2.0);
        let link = link.map(|id| NSString::from_str(&format!("{LINK_PREFIX}{id}")));
        let mut keys: Vec<&NSString> = unsafe {
            vec![
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
            ]
        };
        let mut values: Vec<&AnyObject> = vec![font.as_ref(), color.as_ref(), style.as_ref()];
        if let Some(link) = &link {
            keys.push(unsafe { NSLinkAttributeName });
            values.push(link.as_ref());
        }
        let attributes = NSDictionary::from_slices(&keys, &values);
        let piece = unsafe {
            NSMutableAttributedString::initWithString_attributes(
                NSMutableAttributedString::alloc(),
                &NSString::from_str(text),
                Some(&attributes),
            )
        };
        self.0.appendAttributedString(&piece);
    }

    fn title(&self, text: &str) {
        let font = NSFont::systemFontOfSize_weight(18.0, unsafe { NSFontWeightBold });
        self.push(
            &format!("{text}\n"),
            &font,
            &NSColor::labelColor(),
            8.0,
            None,
        );
    }

    fn heading(&self, text: &str) {
        let font = NSFont::systemFontOfSize_weight(11.0, unsafe { NSFontWeightSemibold });
        let color = NSColor::secondaryLabelColor();
        self.push(
            &format!("\n{}\n", text.to_uppercase()),
            &font,
            &color,
            4.0,
            None,
        );
    }

    fn body(&self, text: &str) {
        let font = NSFont::systemFontOfSize(13.0);
        self.push(
            &format!("{}\n", text.trim_end()),
            &font,
            &NSColor::labelColor(),
            3.0,
            None,
        );
    }

    fn field(&self, name: &str, value: &str) {
        if value.is_empty() {
            return;
        }
        let font = NSFont::systemFontOfSize(12.0);
        self.push(
            &format!("{name}: "),
            &font,
            &NSColor::secondaryLabelColor(),
            2.0,
            None,
        );
        self.push(
            &format!("{value}\n"),
            &font,
            &NSColor::labelColor(),
            2.0,
            None,
        );
    }

    fn link(&self, snapshot: &Snapshot, id: &str) {
        let font = NSFont::systemFontOfSize(13.0);
        let suffix = match snapshot.get(id) {
            Some(i) => format!("  {}  [{}]", i.title, status_label(&i.status)),
            None => String::new(),
        };
        self.push(id, &font, &NSColor::linkColor(), 3.0, Some(id));
        self.push(
            &format!("{suffix}\n"),
            &font,
            &NSColor::labelColor(),
            3.0,
            None,
        );
    }
}

pub fn status_label(status: &str) -> &str {
    match status {
        "open" => "open",
        "in_progress" => "in progress",
        "blocked" => "blocked",
        "deferred" => "deferred",
        "closed" => "done",
        other => other,
    }
}

fn format_local(iso: &str, pattern: &str) -> String {
    let Some(seconds) = time::parse(iso) else {
        return iso.to_string();
    };
    let formatter = NSDateFormatter::new();
    formatter.setDateFormat(Some(&NSString::from_str(pattern)));
    let date = NSDate::dateWithTimeIntervalSince1970(seconds as f64);
    formatter.stringFromDate(&date).to_string()
}

/// Date and time in the local time zone.
pub fn date_time(iso: &str) -> String {
    format_local(iso, "yyyy-MM-dd HH:mm")
}

/// Compact form for the table.
pub fn short_date_time(iso: &str) -> String {
    format_local(iso, "MM-dd HH:mm")
}

pub fn placeholder(text: &str) -> Retained<NSMutableAttributedString> {
    let doc = Doc::new();
    let font = NSFont::systemFontOfSize(13.0);
    doc.push(text, &font, &NSColor::secondaryLabelColor(), 0.0, None);
    doc.0
}

/// Summary of a multiple selection.
pub fn render_many(snapshot: &Snapshot, ids: &[String]) -> Retained<NSMutableAttributedString> {
    let issues: Vec<&Issue> = ids.iter().filter_map(|id| snapshot.get(id)).collect();
    let doc = Doc::new();
    doc.title(&format!("Selected tasks: {}", issues.len()));
    for status in ["in_progress", "open", "blocked", "deferred", "closed"] {
        let count = issues.iter().filter(|i| i.status == status).count();
        if count > 0 {
            doc.field(status_label(status), &count.to_string());
        }
    }
    let now = time::now();
    let spent: i64 = issues.iter().filter_map(|i| i.elapsed(now)).sum();
    if spent > 0 {
        doc.field("Total time", &time::duration(spent));
    }
    doc.heading("Tasks");
    for issue in issues {
        doc.link(snapshot, &issue.id);
    }
    doc.0
}

pub fn render(snapshot: &Snapshot, issue: &Issue) -> Retained<NSMutableAttributedString> {
    let doc = Doc::new();
    doc.title(&issue.title);

    let mut status = status_label(&issue.status).to_string();
    if snapshot.is_blocked(&issue.id) && issue.status != "blocked" {
        status.push_str(" (blocked)");
    }
    doc.field("ID", &issue.id);
    doc.field("Status", &status);
    if let Some(step) = snapshot.step(&issue.id) {
        doc.field("Order", &format!("step {} of {}", step.step, step.of));
    }
    if let Some(spent) = issue.elapsed(time::now()) {
        let name = if issue.status == "closed" {
            "Time taken"
        } else {
            "In progress for"
        };
        doc.field(name, &time::duration(spent));
    }
    doc.field("Priority", &format!("P{}", issue.priority));
    doc.field("Type", &issue.issue_type);
    doc.field("Labels", &issue.labels.join(", "));
    doc.field("Assignee", &issue.assignee);
    doc.field("Owner", &issue.owner);
    doc.field("Created by", &issue.created_by);
    if let Some(minutes) = issue.estimated_minutes {
        doc.field("Estimate", &format!("{minutes} min"));
    }
    doc.field("Created", &date_time(&issue.created_at));
    doc.field("Started", &date_time(&issue.started_at));
    doc.field("Updated", &date_time(&issue.updated_at));
    doc.field("Closed", &date_time(&issue.closed_at));
    doc.field("Due", &date_time(&issue.due_at));
    doc.field("Deferred until", &date_time(&issue.defer_until));

    for (name, text) in [
        ("Description", &issue.description),
        ("Design", &issue.design),
        ("Acceptance criteria", &issue.acceptance_criteria),
        ("Notes", &issue.notes),
        ("Close reason", &issue.close_reason),
    ] {
        if !text.trim().is_empty() {
            doc.heading(name);
            doc.body(text);
        }
    }

    let outgoing = |kind: &str| -> Vec<&str> {
        issue
            .dependencies
            .iter()
            .filter(|d| d.kind == kind)
            .map(|d| d.depends_on_id.as_str())
            .collect()
    };
    let incoming = |kind: &str| -> Vec<&str> {
        snapshot
            .dependents(&issue.id)
            .iter()
            .filter(|(_, k)| k == kind)
            .map(|(id, _)| id.as_str())
            .collect()
    };
    for (name, ids) in [
        ("Parent", outgoing("parent-child")),
        ("Subtasks", incoming("parent-child")),
        ("Waiting for", outgoing("blocks")),
        ("Blocks", incoming("blocks")),
        ("Discovered from", outgoing("discovered-from")),
        ("Discovered here", incoming("discovered-from")),
        ("Related", outgoing("related")),
        ("Supersedes", outgoing("supersedes")),
    ] {
        if !ids.is_empty() {
            doc.heading(&format!("{name} ({})", ids.len()));
            for id in ids {
                doc.link(snapshot, id);
            }
        }
    }

    if !issue.comments.is_empty() {
        doc.heading(&format!("Comments ({})", issue.comments.len()));
        for comment in &issue.comments {
            doc.field(&comment.author, &date_time(&comment.created_at));
            doc.body(&comment.text);
        }
    }
    doc.0
}
