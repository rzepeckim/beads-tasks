//! The values each property can take. The inspector popups and the context
//! menu are built from the same lists.

use objc2::rc::Retained;
use objc2_app_kit::NSColor;

pub const STATUSES: [&str; 5] = ["open", "in_progress", "blocked", "deferred", "closed"];
pub const TYPES: [&str; 6] = ["task", "bug", "feature", "chore", "epic", "decision"];
pub const PRIORITIES: [&str; 5] = [
    "P0 · Urgent",
    "P1 · High",
    "P2 · Medium",
    "P3 · Low",
    "P4 · Lowest",
];
const ESTIMATES: [(i64, &str); 7] = [
    (0, "No estimate"),
    (15, "15 min"),
    (30, "30 min"),
    (60, "1 h"),
    (120, "2 h"),
    (240, "4 h"),
    (480, "1 d"),
];

pub struct Choice {
    pub title: String,
    pub command: String,
    pub icon: Option<(&'static str, Retained<NSColor>)>,
    pub current: bool,
}

pub fn status_icon(status: &str, blocked: bool) -> (&'static str, Retained<NSColor>) {
    match status {
        "closed" => ("checkmark.circle.fill", NSColor::systemGreenColor()),
        "in_progress" => ("circle.lefthalf.filled", NSColor::systemBlueColor()),
        "deferred" => ("moon.zzz", NSColor::systemGrayColor()),
        "blocked" => ("lock.fill", NSColor::systemOrangeColor()),
        _ if blocked => ("lock.fill", NSColor::systemOrangeColor()),
        _ => ("circle", NSColor::secondaryLabelColor()),
    }
}

pub fn priority_icon(priority: i64) -> (&'static str, Retained<NSColor>) {
    match priority {
        0 => ("exclamationmark.square.fill", NSColor::systemRedColor()),
        1 => ("chevron.up.2", NSColor::systemOrangeColor()),
        2 => ("equal", NSColor::secondaryLabelColor()),
        3 => ("chevron.down", NSColor::secondaryLabelColor()),
        _ => ("chevron.down.2", NSColor::tertiaryLabelColor()),
    }
}

fn plain(title: &str, command: String, current: bool) -> Choice {
    Choice {
        title: title.to_string(),
        command,
        icon: None,
        current,
    }
}

pub fn statuses(current: &str) -> Vec<Choice> {
    STATUSES
        .iter()
        .map(|&status| Choice {
            title: super::detail::status_name(status),
            command: format!("status={status}"),
            icon: Some(status_icon(status, false)),
            current: status == current,
        })
        .collect()
}

pub fn priorities(current: Option<i64>) -> Vec<Choice> {
    (0..5)
        .map(|p| Choice {
            title: PRIORITIES[p as usize].to_string(),
            command: format!("priority={p}"),
            icon: Some(priority_icon(p)),
            current: current == Some(p),
        })
        .collect()
}

pub fn types(current: &str) -> Vec<Choice> {
    let mut list: Vec<Choice> = TYPES
        .iter()
        .map(|&kind| plain(kind, format!("type={kind}"), kind == current))
        .collect();
    // Projects may define their own types; keep the present one selectable.
    if !current.is_empty() && !TYPES.contains(&current) {
        list.push(plain(current, format!("type={current}"), true));
    }
    list
}

pub fn sprints(all: &[String], current: Option<&str>) -> Vec<Choice> {
    let mut list = vec![plain("No sprint", "sprint=".into(), current.is_none())];
    list.extend(all.iter().map(|label| {
        let name = label.strip_prefix("sprint-").unwrap_or(label);
        plain(name, format!("sprint={label}"), current == Some(label))
    }));
    list
}

pub fn estimates(current: i64) -> Vec<Choice> {
    let mut list: Vec<Choice> = ESTIMATES
        .iter()
        .map(|&(m, title)| plain(title, format!("estimate={m}"), m == current))
        .collect();
    if !ESTIMATES.iter().any(|&(m, _)| m == current) {
        list.push(plain(
            &format!("{current} min"),
            format!("estimate={current}"),
            true,
        ));
    }
    list
}

/// `due` or `defer`: the present date first, then the usual shortcuts.
pub fn dates(key: &str, current: &str) -> Vec<Choice> {
    let mut list = Vec::new();
    if !current.is_empty() {
        list.push(plain(current, String::new(), true));
    }
    list.extend(
        [
            ("None", ""),
            ("Tomorrow", "1"),
            ("In 3 days", "3"),
            ("In a week", "7"),
            ("In a month", "30"),
            ("Pick a date…", "pick"),
        ]
        .map(|(title, value)| {
            plain(
                title,
                format!("{key}={value}"),
                current.is_empty() && value.is_empty(),
            )
        }),
    );
    list
}
