//! Context menu of the task table and copying of the selected tasks.

use super::{Controller, choices, detail};
use crate::model::{Issue, Row, Snapshot};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{NSIndexSet, NSString, ns_string};

/// What gets copied, carried in the menu item tag.
#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Id,
    Title,
    Line,
    Markdown,
    Details,
    Command,
}

pub(super) const FORMATS: [(Format, &str); 6] = [
    (Format::Id, "Copy ID"),
    (Format::Title, "Copy Title"),
    (Format::Line, "Copy ID and Title"),
    (Format::Markdown, "Copy as Markdown List"),
    (Format::Details, "Copy Full Details"),
    (Format::Command, "Copy “bd show” Command"),
];

fn text(format: Format, issues: &[&Issue]) -> String {
    let lines = |line: fn(&Issue) -> String| {
        let all: Vec<String> = issues.iter().map(|i| line(i)).collect();
        all.join("\n")
    };
    match format {
        Format::Id => lines(|i| i.id.clone()),
        Format::Title => lines(|i| i.title.clone()),
        Format::Line => lines(|i| format!("{}\t{}", i.id, i.title)),
        Format::Markdown => lines(|i| {
            let mark = if i.status == "closed" { "x" } else { " " };
            format!("- [{mark}] {} {}", i.id, i.title)
        }),
        Format::Details => issues
            .iter()
            .map(|i| details(i))
            .collect::<Vec<_>>()
            .join("\n\n---\n\n"),
        Format::Command => {
            let ids: Vec<&str> = issues.iter().map(|i| i.id.as_str()).collect();
            format!("bd show {}", ids.join(" "))
        }
    }
}

fn details(issue: &Issue) -> String {
    let mut out = format!(
        "# {} {}\n\nStatus: {} · P{}",
        issue.id,
        issue.title,
        detail::status_label(&issue.status),
        issue.priority
    );
    let sprint = Snapshot::sprint_names(issue);
    if !sprint.is_empty() {
        out.push_str(&format!(" · sprint {sprint}"));
    }
    for (name, body) in [
        ("Description", &issue.description),
        ("Design", &issue.design),
        ("Acceptance Criteria", &issue.acceptance_criteria),
        ("Notes", &issue.notes),
    ] {
        if !body.trim().is_empty() {
            out.push_str(&format!("\n\n## {name}\n\n{}", body.trim_end()));
        }
    }
    out
}

impl Controller {
    /// Ids of the selected rows, in table order.
    pub(super) fn table_selection_ids(&self) -> Vec<String> {
        let rows = self.ui().table.selectedRowIndexes();
        let state = self.ivars().state.borrow();
        (0..state.rows.len())
            .filter(|&row| rows.containsIndex(row))
            .filter_map(|row| state.issue_at(row).map(|i| i.id.clone()))
            .collect()
    }

    pub(super) fn copy_issues(&self, ids: &[String], format: Format) {
        let copied = {
            let state = self.ivars().state.borrow();
            let Some(snapshot) = state.snapshot() else {
                return;
            };
            let issues: Vec<&Issue> = ids.iter().filter_map(|id| snapshot.get(id)).collect();
            if issues.is_empty() {
                return;
            }
            text(format, &issues)
        };
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        board.setString_forType(&NSString::from_str(&copied), unsafe {
            NSPasteboardTypeString
        });
    }

    pub(super) fn copy_menu_item(&self, tag: isize) {
        let targets = self.ivars().state.borrow().targets.clone();
        if let Some(&(format, _)) = FORMATS.get(tag as usize) {
            self.copy_issues(&targets, format);
        }
    }

    /// Rebuilt on every right click. As in Finder, a click inside the
    /// selection acts on all of it, a click outside only on that row.
    pub(super) fn fill_context_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        let table = self.active_table();
        let Ok(clicked) = usize::try_from(table.clickedRow()) else {
            return;
        };
        let targets = if self.on_overview() {
            // Rows belong to different projects; selecting one makes its
            // project the current one, which the commands below act on.
            table.selectRowIndexes_byExtendingSelection(
                &NSIndexSet::indexSetWithIndex(clicked),
                false,
            );
            self.picked()
        } else if table.selectedRowIndexes().containsIndex(clicked) {
            self.table_selection_ids()
        } else {
            let state = self.ivars().state.borrow();
            match state.rows.get(clicked) {
                Some(Row::Issue(_)) => state.issue_at(clicked).map(|i| i.id.clone()),
                _ => None,
            }
            .into_iter()
            .collect()
        };
        if targets.is_empty() {
            return;
        }

        let add = |into: &NSMenu, title: &str, action, tag: isize| {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(self.mtm()),
                    &NSString::from_str(title),
                    Some(action),
                    ns_string!(""),
                )
            };
            unsafe { item.setTarget(Some(self)) };
            item.setTag(tag);
            into.addItem(&item);
        };
        if targets.len() > 1 {
            let header = NSMenuItem::sectionHeaderWithTitle(
                &NSString::from_str(&format!("Selected: {}", targets.len())),
                self.mtm(),
            );
            menu.addItem(&header);
        }
        let submenu = |into: &NSMenu, title: &str, items: &NSMenu| {
            let holder = NSMenuItem::new(self.mtm());
            holder.setTitle(&NSString::from_str(title));
            holder.setSubmenu(Some(items));
            into.addItem(&holder);
        };
        let separator = || menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        let (sprints, current) = {
            let state = self.ivars().state.borrow();
            let snapshot = state.snapshot();
            let sprints: Vec<String> = snapshot
                .map(|s| s.sprints().into_iter().map(|s| s.label).collect())
                .unwrap_or_default();
            // Check marks only make sense for a single task.
            let current = match targets.as_slice() {
                [id] => snapshot.and_then(|s| s.get(id)).cloned(),
                _ => None,
            };
            (sprints, current)
        };
        let status = current.as_ref().map_or("", |i| i.status.as_str());
        let priority = current.as_ref().map(|i| i.priority);
        let kind = current.as_ref().map_or("", |i| i.issue_type.as_str());
        let sprint = match &current {
            Some(issue) => Snapshot::sprint_label(issue),
            None => Some(""),
        };
        submenu(menu, "Status", &self.choice_menu(choices::statuses(status)));
        submenu(
            menu,
            "Priority",
            &self.choice_menu(choices::priorities(priority)),
        );
        submenu(menu, "Type", &self.choice_menu(choices::types(kind)));
        submenu(
            menu,
            "Sprint",
            &self.choice_menu(choices::sprints(&sprints, sprint)),
        );
        submenu(
            menu,
            "Due Date",
            &self.choice_menu(choices::dates("due", "")),
        );
        submenu(
            menu,
            "Defer",
            &self.choice_menu(choices::dates("defer", "")),
        );
        separator();

        let copy = NSMenu::new(self.mtm());
        for (tag, (_, title)) in FORMATS.iter().enumerate() {
            add(&copy, title, sel!(copyTargets:), tag as isize);
        }
        submenu(menu, "Copy", &copy);
        if let Some(label) = self.sprint_of(&targets) {
            let name = label.strip_prefix("sprint-").unwrap_or(&label);
            add(
                menu,
                &format!("Show Sprint {name}"),
                sel!(showTargetSprint:),
                0,
            );
        }
        add(
            menu,
            "Show Project Folder in Finder",
            sel!(revealCurrent:),
            0,
        );
        separator();
        menu.addItem(&super::widgets::menu_item(
            "Delete…",
            sel!(applyToTargets:),
            "delete",
            self,
        ));
        self.ivars().state.borrow_mut().targets = targets;
    }

    /// The sprint of a single task that is not already being browsed.
    fn sprint_of(&self, ids: &[String]) -> Option<String> {
        let [id] = ids else {
            return None;
        };
        let state = self.ivars().state.borrow();
        let issue = state.snapshot().and_then(|s| s.get(id))?;
        let label = Snapshot::sprint_label(issue)?;
        (state.sprint.as_deref() != Some(label)).then(|| label.to_string())
    }

    pub(super) fn show_target_sprint(&self) {
        let targets = self.ivars().state.borrow().targets.clone();
        let Some(label) = self.sprint_of(&targets) else {
            return;
        };
        {
            let mut state = self.ivars().state.borrow_mut();
            state.overview = false;
            state.sprint = Some(label);
            state.picked = targets;
        }
        self.rebuild_sidebar();
        self.open_selection();
    }

    pub(super) fn context_menu(&self) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        menu.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(self)));
        menu
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(id: &str, status: &str) -> Issue {
        Issue {
            id: id.into(),
            title: format!("Title {id}"),
            status: status.into(),
            ..Issue::default()
        }
    }

    #[test]
    fn copy_formats_cover_every_selected_task() {
        let (a, b) = (issue("x-1", "closed"), issue("x-2", "open"));
        let both = [&a, &b];
        assert_eq!(text(Format::Id, &both), "x-1\nx-2");
        assert_eq!(text(Format::Line, &both), "x-1\tTitle x-1\nx-2\tTitle x-2");
        assert_eq!(
            text(Format::Markdown, &both),
            "- [x] x-1 Title x-1\n- [ ] x-2 Title x-2"
        );
        assert_eq!(text(Format::Command, &both), "bd show x-1 x-2");
    }

    #[test]
    fn details_include_only_filled_sections() {
        let mut task = issue("x-1", "in_progress");
        task.priority = 2;
        task.labels = vec!["sprint-s03".into()];
        task.description = "Body\n".into();
        assert_eq!(
            text(Format::Details, &[&task]),
            "# x-1 Title x-1\n\nStatus: in progress · P2 · sprint s03\n\n## Description\n\nBody"
        );
    }
}
