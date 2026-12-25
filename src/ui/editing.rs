//! Every way of changing a task ends up here: the inspector, the context menu,
//! keyboard shortcuts and undo.

use super::{Controller, choices, dialogs};
use crate::edit::{Change, Text};
use crate::journal::Entry;
use crate::model::{Comment, Issue};
use crate::{bd, time};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSNumber, NSPoint, NSString, NSUndoManager, ns_string};
use std::path::{Path, PathBuf};

/// Log lines for changes to tasks of one project: (id, title, what).
fn journal_entries(project: &Path, changes: Vec<(String, String, String)>) -> Vec<Entry> {
    let at = time::now();
    let project = super::folder_name(project);
    changes
        .into_iter()
        .map(|(id, title, what)| Entry {
            at,
            project: project.clone(),
            id,
            title,
            what,
            manual: true,
        })
        .collect()
}

/// One undoable step.
pub struct Step {
    project: PathBuf,
    edits: Vec<(String, Change)>,
    name: String,
}

impl Controller {
    pub(super) fn undo_manager(&self) -> Retained<NSUndoManager> {
        self.ivars()
            .undo
            .get_or_init(|| NSUndoManager::new(self.mtm()))
            .clone()
    }

    /// Typing inside the text editor is undone apart from changes to tasks.
    pub(super) fn text_undo_manager(&self) -> Retained<NSUndoManager> {
        self.ivars()
            .text_undo
            .get_or_init(|| NSUndoManager::new(self.mtm()))
            .clone()
    }

    fn writer(&self) -> &DispatchRetained<DispatchQueue> {
        // Serial, so edits reach `bd` in the order they were made.
        self.ivars()
            .writer
            .get_or_init(|| DispatchQueue::new("local.beads-viewer.write", None))
    }

    pub(super) fn current_project(&self) -> Option<PathBuf> {
        let state = self.ivars().state.borrow();
        state.projects.get(state.project).map(|p| p.path.clone())
    }

    /// Runs `bd` commands in the background and reloads the project afterwards.
    fn write(
        &self,
        project: PathBuf,
        commands: Vec<Vec<String>>,
        done: impl FnOnce(&Controller, String) + Send + 'static,
    ) {
        if commands.is_empty() {
            return;
        }
        self.ivars().pending.set(self.ivars().pending.get() + 1);
        self.writer().exec_async(move || {
            let mut result = Ok(String::new());
            for command in &commands {
                result = bd::write(&project, command);
                if result.is_err() {
                    break;
                }
            }
            DispatchQueue::main().exec_async(move || {
                super::with_controller(|c| {
                    c.ivars().pending.set(c.ivars().pending.get() - 1);
                    match result {
                        Ok(output) => done(c, output),
                        Err(error) => dialogs::error("bd refused the change", &error, c),
                    }
                    let index = c
                        .ivars()
                        .state
                        .borrow()
                        .projects
                        .iter()
                        .position(|p| p.path == project);
                    if let Some(index) = index {
                        c.load(index);
                    }
                });
            });
        });
    }

    /// Redraws after the current event, so the control that caused the change
    /// is not torn down while it is still being handled.
    pub(super) fn redraw_soon(&self) {
        self.ivars().state.borrow_mut().force = true;
        DispatchQueue::main().exec_async(|| {
            super::with_controller(|c| {
                c.rebuild_sidebar();
                c.show_issues();
            });
        });
    }

    /// Applies changes to tasks of one project: at once on screen, then in `bd`.
    fn edit(&self, project: PathBuf, edits: Vec<(String, Change)>, name: String) {
        let now = time::now();
        let mut commands = Vec::new();
        let mut inverse = Vec::new();
        let mut log = Vec::new();
        {
            let mut state = self.ivars().state.borrow_mut();
            let Some(snapshot) = state
                .projects
                .iter_mut()
                .find(|p| p.path == project)
                .and_then(|p| p.snapshot.as_mut())
            else {
                return;
            };
            for (id, change) in edits {
                let Some(issue) = snapshot.get(&id) else {
                    continue;
                };
                if change.is_noop(issue) {
                    continue;
                }
                commands.extend(change.commands(issue));
                log.push((id.clone(), issue.title.clone(), change.describe(issue)));
                inverse.push((id.clone(), change.inverse(issue)));
                snapshot.edit(&id, |issue| change.apply(issue, now));
            }
        }
        if commands.is_empty() {
            return;
        }
        self.remember(Step {
            project: project.clone(),
            edits: inverse,
            name,
        });
        self.redraw_soon();
        let entries = journal_entries(&project, log);
        self.write(project, commands, |c, _| c.record(entries));
    }

    fn remember(&self, step: Step) {
        let undo = self.undo_manager();
        let number = NSNumber::new_usize(self.ivars().history.borrow().len());
        undo.setActionName(&NSString::from_str(&step.name));
        self.ivars().history.borrow_mut().push(step);
        unsafe {
            undo.registerUndoWithTarget_selector_object(self, sel!(performUndo:), Some(&number))
        };
    }

    /// Undo and redo both come through here; applying a step records its opposite.
    pub(super) fn undo_step(&self, number: &NSNumber) {
        let step = {
            let history = self.ivars().history.borrow();
            history
                .get(number.as_usize())
                .map(|s| (s.project.clone(), s.edits.clone(), s.name.clone()))
        };
        if let Some((project, edits, name)) = step {
            self.edit(project, edits, name);
        }
    }

    /// Builds one change per task from its present values.
    pub(super) fn change_each(
        &self,
        ids: &[String],
        name: &str,
        change: impl Fn(&Issue) -> Change,
    ) {
        let Some(project) = self.current_project() else {
            return;
        };
        let edits: Vec<(String, Change)> = {
            let state = self.ivars().state.borrow();
            let Some(snapshot) = state.snapshot() else {
                return;
            };
            ids.iter()
                .filter_map(|id| snapshot.get(id))
                .map(|issue| (issue.id.clone(), change(issue)))
                .collect()
        };
        if edits.len() > 1 && name != "Change Status" {
            let title = format!("{name} of {} tasks?", edits.len());
            if !dialogs::confirm_bulk(&title, self) {
                return self.redraw_soon();
            }
        }
        self.edit(project, edits, name.to_string());
    }

    pub(super) fn set_title(&self, id: &str, title: &str) {
        let title = title.trim().to_string();
        self.change_each(&[id.to_string()], "Rename", |_| {
            Change::Title(title.clone())
        });
    }

    pub(super) fn set_assignee(&self, id: &str, name: &str) {
        let name = name.trim().to_string();
        let claimed_by = {
            let state = self.ivars().state.borrow();
            state
                .snapshot()
                .and_then(|s| s.get(id))
                .filter(|i| i.is_claimed() && i.assignee != name)
                .map(|i| i.assignee.clone())
        };
        if let Some(holder) = claimed_by {
            let question = format!("{holder} is working on {id}");
            let detail = "";
            if !dialogs::confirm(
                "person.circle.fill",
                &question,
                detail,
                "Change Assignee",
                self,
            ) {
                self.redraw_soon();
                return;
            }
        }
        self.change_each(&[id.to_string()], "Change Assignee", |_| {
            Change::Assignee(name.clone())
        });
    }

    /// Labels typed by hand; sprints have their own control and stay.
    pub(super) fn set_labels(&self, id: &str, labels: Vec<String>) {
        self.change_each(&[id.to_string()], "Change Labels", |issue| {
            let mut all: Vec<String> = issue
                .labels
                .iter()
                .filter(|l| l.starts_with("sprint-"))
                .cloned()
                .collect();
            for label in &labels {
                if !all.contains(label) {
                    all.push(label.clone());
                }
            }
            Change::Labels(all)
        });
    }

    /// Adds a label to all the tasks, or takes it away when all have it.
    fn toggle_label(&self, ids: &[String], label: &str) {
        let everywhere = {
            let state = self.ivars().state.borrow();
            state.snapshot().is_some_and(|s| {
                ids.iter()
                    .filter_map(|id| s.get(id))
                    .all(|i| i.labels.iter().any(|l| l == label))
            })
        };
        self.change_each(ids, "Change Labels", |issue| {
            let mut all = issue.labels.clone();
            all.retain(|l| l != label);
            if !everywhere {
                all.push(label.to_string());
            }
            Change::Labels(all)
        });
    }

    pub(super) fn set_status(&self, ids: &[String], status: &str) {
        let mut reason = String::new();
        if status != "closed" && ids.len() > 1 {
            let title = format!("Change status of {} tasks?", ids.len());
            if !dialogs::confirm_bulk(&title, self) {
                return self.redraw_soon();
            }
        }
        if status == "closed" {
            let mut detail = self.holders(ids);
            if let [id] = ids {
                detail = format!("{}\n{detail}", self.title_of(id));
            }
            match dialogs::close_reason(ids.len(), detail.trim(), self) {
                Some(text) => reason = text,
                None => return self.redraw_soon(),
            }
        }
        self.change_each(ids, "Change Status", |_| {
            Change::Status(status.to_string(), reason.clone())
        });
    }

    fn title_of(&self, id: &str) -> String {
        let state = self.ivars().state.borrow();
        state
            .snapshot()
            .and_then(|s| s.get(id))
            .map_or_else(String::new, |i| i.title.clone())
    }

    /// Who is working on the tasks, for the question before closing them.
    fn holders(&self, ids: &[String]) -> String {
        let state = self.ivars().state.borrow();
        let mut lines: Vec<String> = ids
            .iter()
            .filter_map(|id| state.snapshot()?.get(id))
            .filter(|i| !i.assignee.is_empty())
            .map(|i| format!("{} is assigned to {}.", i.id, i.assignee))
            .collect();
        lines.truncate(5);
        lines.join("\n")
    }

    /// A due or defer date from a menu value: days ahead or a picked day.
    fn set_date(&self, ids: &[String], key: &str, value: &str) {
        let date = match value {
            "" => String::new(),
            "pick" => match dialogs::pick_date(self) {
                Some(date) => date,
                None => return self.redraw_soon(),
            },
            days => match days.parse::<i64>() {
                Ok(days) => dialogs::days_ahead(days),
                Err(_) => value.to_string(),
            },
        };
        match key {
            "due" => self.change_each(ids, "Change Due Date", |_| Change::Due(date.clone())),
            _ => self.change_each(ids, "Defer", |_| Change::Defer(date.clone())),
        }
    }

    /// Carries out a `key=value` command from a control or menu item.
    pub(super) fn perform(&self, command: &str, ids: &[String]) {
        let (key, value) = command.split_once('=').unwrap_or((command, ""));
        match key {
            "status" => self.set_status(ids, value),
            "priority" => {
                if let Ok(priority) = value.parse() {
                    self.change_each(ids, "Change Priority", |_| Change::Priority(priority));
                }
            }
            "type" => self.change_each(ids, "Change Type", |_| Change::Kind(value.to_string())),
            "sprint" => {
                let sprint = (!value.is_empty()).then_some(value);
                self.change_each(ids, "Change Sprint", |issue| Change::sprint(issue, sprint));
            }
            "estimate" => {
                if let Ok(minutes) = value.parse() {
                    self.change_each(ids, "Change Estimate", |_| Change::Estimate(minutes));
                }
            }
            "due" | "defer" => self.set_date(ids, key, value),
            "assignee" => self.change_each(ids, "Change Assignee", |_| {
                Change::Assignee(value.to_string())
            }),
            "label" => self.toggle_label(ids, value),
            "edit" => {
                if let (Some(text), [id]) = (Text::from_flag(value), ids) {
                    self.start_editing(id, text);
                }
            }
            "cancel" => self.stop_editing(),
            "save" => self.save_text(),
            "comment" => self.send_comment(),
            "open" => self.open_issue(value),
            "copy-id" => self.copy_issues(ids, super::actions::Format::Id),
            "delete" => self.delete(ids),
            "filter" => {
                if let Some(filter) = crate::model::Filter::ALL
                    .into_iter()
                    .find(|f| f.title().eq_ignore_ascii_case(value))
                {
                    self.leave_overview();
                    self.set_filter(filter);
                    self.show_issues();
                }
            }
            _ => {}
        }
    }

    fn start_editing(&self, id: &str, text: Text) {
        self.open_details();
        {
            let mut state = self.ivars().state.borrow_mut();
            state.editing = Some((id.to_string(), text));
            // The other section's draft must not leak into this one.
            state.fields.editor = None;
            state.force = true;
        }
        self.show_detail();
        let editor = self.ivars().state.borrow().fields.editor.clone();
        if let Some(editor) = editor {
            self.ui().window.makeFirstResponder(Some(&editor));
            editor.scrollRangeToVisible(NSTextInputClient::selectedRange(&*editor));
        }
    }

    pub(super) fn stop_editing(&self) {
        {
            let mut state = self.ivars().state.borrow_mut();
            state.editing = None;
            state.fields.editor = None;
        }
        self.text_undo_manager().removeAllActions();
        self.focus_table();
        self.redraw_soon();
    }

    fn save_text(&self) {
        let (editing, editor) = {
            let state = self.ivars().state.borrow();
            (state.editing.clone(), state.fields.editor.clone())
        };
        if let (Some((id, text)), Some(editor)) = (editing, editor) {
            let value = editor.string().to_string().trim_end().to_string();
            self.stop_editing();
            self.change_each(&[id], &format!("Edit {}", text.title()), |_| {
                Change::Text(text, value.clone())
            });
        }
    }

    pub(super) fn send_comment(&self) {
        let (id, field) = {
            let state = self.ivars().state.borrow();
            (state.selected.clone(), state.fields.comment.clone())
        };
        let (Some(id), Some(field), Some(project)) = (id, field, self.current_project()) else {
            return;
        };
        let text = field.stringValue().to_string().trim().to_string();
        if text.is_empty() {
            return;
        }
        field.setStringValue(ns_string!(""));
        {
            let mut state = self.ivars().state.borrow_mut();
            let index = state.project;
            if let Some(snapshot) = state.projects[index].snapshot.as_mut() {
                let comment = Comment {
                    author: "You".into(),
                    text: text.clone(),
                    created_at: time::format(time::now()),
                };
                snapshot.edit(&id, |issue| issue.comments.push(comment));
            }
        }
        self.redraw_soon();
        let command = ["comments", "add", &id, "--", &text]
            .map(String::from)
            .to_vec();
        let title = self.title_of(&id);
        let what = format!("Comment: {}", text.lines().next().unwrap_or(""));
        let entries = journal_entries(&project, vec![(id.clone(), title, what)]);
        self.write(project, vec![command], |c, _| c.record(entries));
    }

    pub(super) fn delete(&self, ids: &[String]) {
        let Some(project) = self.current_project() else {
            return;
        };
        if ids.is_empty() {
            return;
        }
        // The title says more than the ID; a long selection is cut short.
        let mut lines: Vec<String> = ids.iter().take(4).map(|id| self.title_of(id)).collect();
        if ids.len() > lines.len() {
            lines.push(format!("and {} more", ids.len() - lines.len()));
        }
        let question = match ids {
            [id] => format!("Delete {id}?"),
            _ => format!("Delete {} tasks?", ids.len()),
        };
        let detail = format!("{}\n\nThis cannot be undone.", lines.join("\n"));
        if !dialogs::confirm_delete(&question, &detail, self) {
            return;
        }
        let log = ids
            .iter()
            .map(|id| (id.clone(), self.title_of(id), "Deleted".to_string()))
            .collect();
        let entries = journal_entries(&project, log);
        let mut command = vec!["delete".to_string()];
        command.extend(ids.iter().cloned());
        command.push("--force".into());
        self.write(project, vec![command], |c, _| {
            c.record(entries);
            let mut state = c.ivars().state.borrow_mut();
            state.selected = None;
            state.picked.clear();
        });
    }

    pub(super) fn create(&self, project: PathBuf, command: Vec<String>, title: String) {
        let mut entries = journal_entries(&project, vec![(String::new(), title, "Created".into())]);
        self.write(project, vec![command], move |c, id| {
            let id = id.trim().to_string();
            entries[0].id = id.clone();
            c.record(entries);
            // Selected once the reload brings it in.
            c.ivars().state.borrow_mut().reveal = Some(id);
        });
    }

    /// The tasks a menu bar command or shortcut applies to.
    pub(super) fn picked(&self) -> Vec<String> {
        self.ivars().state.borrow().picked.clone()
    }

    pub(super) fn apply_menu_item(&self, sender: &NSMenuItem, ids: &[String]) {
        let command = sender
            .representedObject()
            .and_then(|o| o.downcast::<NSString>().ok())
            .map(|s| s.to_string());
        if let Some(command) = command {
            self.perform(&command, ids);
        }
    }

    pub(super) fn rename_picked(&self) {
        self.open_details();
        let title = self.ivars().state.borrow().fields.title.clone();
        if let Some(title) = title {
            self.ui().window.makeFirstResponder(Some(&title));
        }
    }

    pub(super) fn write_comment(&self) {
        self.open_details();
        let comment = self.ivars().state.borrow().fields.comment.clone();
        if let Some(comment) = comment {
            self.ui().window.makeFirstResponder(Some(&comment));
            comment.scrollRectToVisible(comment.bounds());
        }
    }

    /// Status or priority menu opened from the keyboard at the selected row.
    pub(super) fn popup_at_selection(&self, key: &str) {
        let table = self.active_table();
        let ids = self.picked();
        if ids.is_empty() || table.selectedRow() < 0 {
            return;
        }
        let list = match key {
            "status" => choices::statuses(""),
            _ => choices::priorities(None),
        };
        let menu = self.choice_menu(list);
        self.ivars().state.borrow_mut().targets = ids;
        let row = table.rectOfRow(table.selectedRow());
        let at = NSPoint::new(row.origin.x + 120.0, row.origin.y + row.size.height);
        let view: &NSView = table;
        menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(view));
    }

    pub(super) fn choice_menu(&self, list: Vec<choices::Choice>) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        for choice in list {
            let item = super::widgets::menu_item(
                &choice.title,
                sel!(applyToTargets:),
                &choice.command,
                self,
            );
            if let Some((name, color)) = &choice.icon {
                item.setImage(super::widgets::tinted(name, color).as_deref());
            }
            if choice.current {
                item.setState(NSControlStateValueOn);
            }
            menu.addItem(&item);
        }
        menu
    }

    /// Commits a field of the inspector when the user leaves it.
    pub(super) fn field_edited(&self, control: &NSControl) {
        let Some(identifier) = control.identifier().map(|i| i.to_string()) else {
            return;
        };
        let Some((key, id)) = identifier.split_once('\u{1f}') else {
            return;
        };
        match key {
            "title" => self.set_title(id, &control.stringValue().to_string()),
            "assignee" => self.set_assignee(id, &control.stringValue().to_string()),
            "labels" => {
                let value: Option<Retained<AnyObject>> = control.objectValue();
                let labels = value
                    .and_then(|v| v.downcast::<objc2_foundation::NSArray>().ok())
                    .map(|list| {
                        list.iter()
                            .filter_map(|item| item.downcast::<NSString>().ok())
                            .map(|s| s.to_string().trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                self.set_labels(id, labels);
            }
            _ => {}
        }
    }

    /// Whether menu shortcuts for tasks would steal keys from a text field.
    pub(super) fn is_typing(&self) -> bool {
        self.ui()
            .window
            .firstResponder()
            .is_some_and(|r| r.downcast::<NSText>().is_ok())
    }
}
