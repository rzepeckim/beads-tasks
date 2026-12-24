//! Filtering by column: header menu, clicks on cells and the chips that show
//! what is currently applied.

use super::{Controller, dialogs, widgets};
use crate::filter::{Column, Operator, Rule};
use crate::model::Snapshot;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSString, ns_string};

impl Controller {
    /// Replaces the rule on the same column, so picking another value narrows
    /// nothing twice.
    pub(super) fn add_rule(&self, rule: Rule) {
        {
            let mut state = self.ivars().state.borrow_mut();
            state.rules.retain(|r| r.column != rule.column);
            state.rules.push(rule);
        }
        self.show_issues();
    }

    /// `None` removes every rule.
    pub(super) fn remove_rule(&self, index: Option<usize>) {
        {
            let mut state = self.ivars().state.borrow_mut();
            match index {
                Some(i) if i < state.rules.len() => {
                    state.rules.remove(i);
                }
                Some(_) => {}
                None => state.rules.clear(),
            }
        }
        self.show_issues();
    }

    /// Asks for operator and value of a filter on `column`.
    pub(super) fn ask_rule(&self, column: Column) {
        let existing = self
            .ivars()
            .state
            .borrow()
            .rules
            .iter()
            .find(|r| r.column == column)
            .cloned();
        let mut draft = existing;
        loop {
            let Some(rule) = dialogs::filter_rule(column, draft.as_ref(), self) else {
                return;
            };
            match rule.problem() {
                Some(problem) => {
                    dialogs::error("Cannot filter", &problem, self);
                    draft = Some(rule);
                }
                None => return self.add_rule(rule),
            }
        }
    }

    /// A click on a status, priority or sprint value filters by it.
    pub(super) fn cell_clicked(&self) {
        let table = &self.ui().table;
        let (row, column) = (table.clickedRow(), table.clickedColumn());
        let modifiers = NSEvent::modifierFlags_class()
            & (NSEventModifierFlags::Command | NSEventModifierFlags::Shift);
        if row < 0 || column < 0 || !modifiers.is_empty() {
            return;
        }
        let Some(identifier) = table
            .tableColumns()
            .iter()
            .nth(column as usize)
            .map(|c| c.identifier().to_string())
        else {
            return;
        };
        let rule = {
            let state = self.ivars().state.borrow();
            let (Some(snapshot), Some(issue)) = (state.snapshot(), state.issue_at(row as usize))
            else {
                return;
            };
            match identifier.as_str() {
                "priority" => Some(Rule::new(
                    Column::Priority,
                    Operator::Is,
                    &issue.priority.to_string(),
                )),
                "sprint" => Snapshot::sprint_label(issue).map(|label| {
                    let name = label.strip_prefix("sprint-").unwrap_or(label);
                    Rule::new(Column::Sprint, Operator::Is, name)
                }),
                "status" => {
                    let value = if snapshot.is_blocked(&issue.id) {
                        "blocked"
                    } else {
                        &issue.status
                    };
                    Some(Rule::new(Column::Status, Operator::Is, value))
                }
                _ => None,
            }
        };
        if let Some(rule) = rule {
            self.add_rule(rule);
        }
    }

    /// Right click on the table header: filter that column, choose columns.
    pub(super) fn fill_header_menu(&self, menu: &NSMenu) {
        menu.removeAllItems();
        let table = &self.ui().table;
        let Some(header) = table.headerView() else {
            return;
        };
        let window_point = self.ui().window.mouseLocationOutsideOfEventStream();
        let column = header.columnAtPoint(header.convertPoint_fromView(window_point, None));
        let clicked = table
            .tableColumns()
            .iter()
            .nth(column.max(0) as usize)
            .filter(|_| column >= 0)
            .and_then(|c| Column::of_table(&c.identifier().to_string()));

        let item = |title: &str, command: &str| {
            widgets::menu_item(title, sel!(filterCommand:), command, self)
        };
        if let Some(clicked) = clicked {
            menu.addItem(&item(
                &format!("Filter by {}…", clicked.title()),
                &format!("ask={}", clicked.title()),
            ));
        }
        let others = NSMenu::new(self.mtm());
        for column in Column::ALL {
            others.addItem(&item(column.title(), &format!("ask={}", column.title())));
        }
        let holder = NSMenuItem::new(self.mtm());
        holder.setTitle(ns_string!("Filter by"));
        holder.setSubmenu(Some(&others));
        menu.addItem(&holder);
        if !self.ivars().state.borrow().rules.is_empty() {
            menu.addItem(&item("Clear Filters", "clear"));
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        menu.addItem(&NSMenuItem::sectionHeaderWithTitle(
            ns_string!("Columns"),
            self.mtm(),
        ));
        for column in table.tableColumns().iter() {
            let identifier = column.identifier().to_string();
            let title = column.title().to_string();
            if identifier == "title" || title.is_empty() {
                continue;
            }
            let toggle = widgets::menu_item(&title, sel!(toggleColumn:), &identifier, self);
            toggle.setState(if column.isHidden() {
                NSControlStateValueOff
            } else {
                NSControlStateValueOn
            });
            menu.addItem(&toggle);
        }
    }

    pub(super) fn filter_command(&self, command: &str) {
        let (key, value) = command.split_once('=').unwrap_or((command, ""));
        match key {
            "ask" => {
                if let Some(column) = Column::ALL.into_iter().find(|c| c.title() == value) {
                    self.ask_rule(column);
                }
            }
            "remove" => self.remove_rule(value.parse().ok()),
            "clear" => self.remove_rule(None),
            _ => {}
        }
    }

    /// One removable chip per active rule.
    pub(super) fn show_rules(&self) {
        let stack = &self.ui().rules;
        for view in stack.arrangedSubviews().iter() {
            stack.removeArrangedSubview(&view);
            view.removeFromSuperview();
        }
        let rules = self.ivars().state.borrow().rules.clone();
        stack.setHidden(rules.is_empty());
        for (index, rule) in rules.iter().enumerate() {
            let chip = widgets::button(
                &rule.describe(),
                Some("xmark.circle.fill"),
                &format!("remove={index}"),
                self,
            );
            unsafe { chip.setAction(Some(sel!(filterButton:))) };
            chip.setImagePosition(NSCellImagePosition::ImageTrailing);
            chip.setControlSize(NSControlSize::Small);
            chip.setToolTip(Some(&NSString::from_str("Remove this filter")));
            stack.addArrangedSubview(&chip);
        }
        if rules.len() > 1 {
            let clear = widgets::link("Clear all", None, "clear", self);
            unsafe { clear.setAction(Some(sel!(filterButton:))) };
            stack.addArrangedSubview(&clear);
        }
    }
}
