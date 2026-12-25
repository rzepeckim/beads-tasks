//! The filter bar above the list: one token per filtered column, always in
//! sight and editable in place. Also filtering by header menu and cell click.

use super::{Controller, choices, detail, widgets};
use crate::filter::{Column, Operator, Rule};
use crate::model::{Filter, Row, Snapshot};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSPoint, NSString, ns_string};

/// Separates the parts of a menu command.
const SEP: char = '\u{1f}';

fn column_named(title: &str) -> Option<Column> {
    Column::ALL.into_iter().find(|c| c.title() == title)
}

fn value_name(column: Column, value: &str) -> String {
    match column {
        Column::Status => detail::status_name(value),
        Column::Priority => format!("P{value}"),
        _ => value.to_string(),
    }
}

fn value_icon(column: Column, value: &str) -> Option<Retained<NSImage>> {
    let (name, color) = match column {
        Column::Status => choices::status_icon(value, false),
        Column::Priority => choices::priority_icon(value.parse().ok()?),
        _ => return None,
    };
    widgets::tinted(name, &color)
}

fn summary(rule: &Rule) -> String {
    let list = rule.choices();
    match list.len() {
        0 => "Choose…".to_string(),
        1 | 2 => list
            .iter()
            .map(|v| value_name(rule.column, v))
            .collect::<Vec<_>>()
            .join(", "),
        n => format!("{n} selected"),
    }
}

impl Controller {
    /// Replaces the rule on the same column, so picking another value narrows
    /// nothing twice. Returns its position.
    pub(super) fn add_rule(&self, rule: Rule) -> usize {
        self.leave_overview();
        // The tiles would otherwise hide finished tasks from a status filter.
        if rule.column == Column::Status {
            self.set_filter(Filter::All);
        }
        let at = {
            let mut state = self.ivars().state.borrow_mut();
            match state.rules.iter().position(|r| r.column == rule.column) {
                Some(at) => {
                    state.rules[at] = rule;
                    at
                }
                None => {
                    state.rules.push(rule);
                    state.rules.len() - 1
                }
            }
        };
        self.show_issues();
        at
    }

    /// A new token for `column`, ready to take its value.
    fn begin_rule(&self, column: Column) {
        let operator = column.operators()[0];
        let existing = self
            .ivars()
            .state
            .borrow()
            .rules
            .iter()
            .position(|r| r.column == column);
        let at = existing.unwrap_or_else(|| self.add_rule(Rule::new(column, operator, "")));
        if !column.choosable() {
            self.focus_value(at);
        }
    }

    fn focus_value(&self, index: usize) {
        fn find(view: &NSView, wanted: &str) -> Option<Retained<NSTextField>> {
            view.subviews()
                .iter()
                .find_map(|child| match child.clone().downcast::<NSTextField>() {
                    Ok(field) if field.identifier().is_some_and(|i| i.to_string() == wanted) => {
                        Some(field)
                    }
                    _ => find(&child, wanted),
                })
        }
        let ui = self.ui();
        ui.window.layoutIfNeeded();
        if let Some(field) = find(&ui.rules, &format!("rule{SEP}{index}")) {
            ui.window.makeFirstResponder(Some(&field));
            field.scrollRectToVisible(field.bounds());
        }
    }

    /// Typing in a text token narrows the list at once.
    pub(super) fn filter_typed(&self, control: &NSControl) {
        let Some(identifier) = control.identifier().map(|i| i.to_string()) else {
            return;
        };
        let Some(("rule", index)) = identifier.split_once(SEP) else {
            return;
        };
        {
            let mut state = self.ivars().state.borrow_mut();
            let Some(rule) = index
                .parse()
                .ok()
                .and_then(|i: usize| state.rules.get_mut(i))
            else {
                return;
            };
            rule.value = control.stringValue().to_string().trim().to_string();
            let color = if !rule.value.is_empty() && rule.problem().is_some() {
                NSColor::systemRedColor()
            } else {
                NSColor::labelColor()
            };
            if let Some(field) = control.downcast_ref::<NSTextField>() {
                field.setTextColor(Some(&color));
            }
            // The token already shows the text; rebuilding would end typing.
            state.rules_drawn = Some(signature(&state.rules, &state.search));
        }
        self.show_issues();
    }

    /// `None` removes every rule.
    pub(super) fn remove_rule(&self, index: Option<usize>) {
        // A focused field must not write into the rule taking its place.
        self.focus_table();
        {
            let mut state = self.ivars().state.borrow_mut();
            match index {
                Some(i) if i < state.rules.len() => {
                    state.rules.remove(i);
                }
                Some(_) => {}
                None => state.clear_filters(),
            }
        }
        self.show_issues();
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

        if let Some(clicked) = clicked {
            menu.addItem(&self.command_item(
                &format!("Filter by {}", clicked.title()),
                &format!("add={}", clicked.title()),
            ));
        }
        let holder = NSMenuItem::new(self.mtm());
        holder.setTitle(ns_string!("Filter by"));
        holder.setSubmenu(Some(&self.columns_menu()));
        menu.addItem(&holder);
        if !self.ivars().state.borrow().rules.is_empty() {
            menu.addItem(&self.command_item("Clear Filters", "clear"));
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

    fn command_item(&self, title: &str, command: &str) -> Retained<NSMenuItem> {
        widgets::menu_item(title, sel!(filterCommand:), command, self)
    }

    /// Every column; the ones with known values open them as a submenu.
    fn columns_menu(&self) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        for column in Column::ALL {
            let item = self.command_item(column.title(), &format!("add={}", column.title()));
            let values = self.values_of(column);
            if !values.is_empty() {
                let submenu = NSMenu::new(self.mtm());
                for value in values {
                    let entry = self.command_item(
                        &value_name(column, &value),
                        &format!("pick={}{SEP}{value}", column.title()),
                    );
                    entry.setImage(value_icon(column, &value).as_deref());
                    submenu.addItem(&entry);
                }
                item.setSubmenu(Some(&submenu));
            }
            menu.addItem(&item);
        }
        menu
    }

    fn values_of(&self, column: Column) -> Vec<String> {
        let state = self.ivars().state.borrow();
        state.snapshot().map_or_else(Vec::new, |s| column.values(s))
    }

    /// Opens the column list under the Filter button.
    pub(super) fn add_filter_menu(&self) {
        if self.on_overview() {
            return;
        }
        let button = self.ui().rules.arrangedSubviews().iter().next();
        if let Some(button) = button {
            drop_down(&self.columns_menu(), &button);
        }
    }

    /// A press on a part of the filter bar.
    pub(super) fn filter_press(&self, command: &str, sender: &NSControl) {
        let (key, value) = command.split_once('=').unwrap_or((command, ""));
        let index: usize = value.parse().unwrap_or(0);
        let rule = self.ivars().state.borrow().rules.get(index).cloned();
        let view: &NSView = sender;
        let menu = NSMenu::new(self.mtm());
        match (key, rule) {
            ("search", _) => return self.find(),
            ("new", _) => return drop_down(&self.columns_menu(), view),
            ("column", Some(rule)) => {
                for column in Column::ALL {
                    let item = self.command_item(
                        column.title(),
                        &format!("column={index}{SEP}{}", column.title()),
                    );
                    if column == rule.column {
                        item.setState(NSControlStateValueOn);
                    }
                    menu.addItem(&item);
                }
            }
            ("operator", Some(rule)) => {
                for operator in rule.column.operators() {
                    let item = self.command_item(
                        operator.title(),
                        &format!("operator={index}{SEP}{}", operator.title()),
                    );
                    if *operator == rule.operator {
                        item.setState(NSControlStateValueOn);
                    }
                    menu.addItem(&item);
                }
            }
            ("value", Some(rule)) => {
                let chosen = rule.choices();
                for value in self.values_of(rule.column) {
                    let item = self.command_item(
                        &value_name(rule.column, &value),
                        &format!("toggle={index}{SEP}{value}"),
                    );
                    item.setImage(value_icon(rule.column, &value).as_deref());
                    if chosen.contains(&value.as_str()) {
                        item.setState(NSControlStateValueOn);
                    }
                    menu.addItem(&item);
                }
            }
            _ => return self.filter_command(command),
        }
        drop_down(&menu, view);
    }

    /// Lists only the tasks that contain `text`, on top of the other filters.
    pub(super) fn narrow(&self, text: &str) {
        self.leave_overview();
        self.ivars().state.borrow_mut().search = text.trim().to_string();
        self.show_issues();
    }

    pub(super) fn filter_command(&self, command: &str) {
        let (key, value) = command.split_once('=').unwrap_or((command, ""));
        let (first, second) = value.split_once(SEP).unwrap_or((value, ""));
        match key {
            "add" => {
                if let Some(column) = column_named(first) {
                    self.begin_rule(column);
                }
            }
            "pick" => {
                if let Some(column) = column_named(first) {
                    self.add_rule(Rule::new(column, Operator::Is, second));
                }
            }
            "remove" => self.remove_rule(value.parse().ok()),
            "clear" => self.remove_rule(None),
            "unsearch" => self.narrow(""),
            _ => self.change_rule(key, first.parse().unwrap_or(usize::MAX), second),
        }
    }

    fn change_rule(&self, key: &str, index: usize, choice: &str) {
        let focus = {
            let mut state = self.ivars().state.borrow_mut();
            let Some(mut rule) = state.rules.get(index).cloned() else {
                return;
            };
            match key {
                "column" => {
                    let Some(column) = column_named(choice) else {
                        return;
                    };
                    if state.rules.iter().any(|r| r.column == column) {
                        return;
                    }
                    rule = Rule::new(column, column.operators()[0], "");
                }
                "operator" => {
                    let operator = rule.column.operators().iter().find(|o| o.title() == choice);
                    let Some(&operator) = operator else {
                        return;
                    };
                    rule.operator = operator;
                }
                "toggle" => rule.toggle(choice),
                _ => return,
            }
            let focus = key != "toggle" && !rule.column.choosable();
            state.rules[index] = rule;
            focus
        };
        if self.ivars().state.borrow().rules[index].column == Column::Status {
            self.set_filter(Filter::All);
        }
        self.show_issues();
        if focus {
            self.focus_value(index);
        }
    }

    /// Redraws the bar when the filters changed, and always the match count.
    pub(super) fn show_rules(&self) {
        let stack = &self.ui().rules;
        let (rules, search, changed, shown) = {
            let mut state = self.ivars().state.borrow_mut();
            let now = Some(signature(&state.rules, &state.search));
            let changed = state.rules_drawn != now;
            state.rules_drawn = now;
            let shown = state
                .rows
                .iter()
                .filter(|r| matches!(r, Row::Issue(_)))
                .count();
            (state.rules.clone(), state.search.clone(), changed, shown)
        };
        let narrowed = !rules.is_empty() || !search.is_empty();
        if changed {
            for view in stack.arrangedSubviews().iter() {
                stack.removeArrangedSubview(&view);
                view.removeFromSuperview();
            }
            let add = self.bar_button("Filter", "new", "Add a filter (F)");
            add.setImage(widgets::symbol("line.3.horizontal.decrease").as_deref());
            add.setImagePosition(NSCellImagePosition::ImageLeading);
            stack.addArrangedSubview(&add);
            if !search.is_empty() {
                stack.addArrangedSubview(&self.search_token(&search));
            }
            for (index, rule) in rules.iter().enumerate() {
                stack.addArrangedSubview(&self.token(index, rule));
            }
            if narrowed {
                stack.addArrangedSubview(&self.bar_button("Clear", "clear", "Remove all filters"));
            }
            let count = NSTextField::labelWithString(ns_string!(""), self.mtm());
            count.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            count.setTextColor(Some(&NSColor::secondaryLabelColor()));
            stack.addView_inGravity(&count, NSStackViewGravity::Trailing);
        }
        let count = stack
            .arrangedSubviews()
            .iter()
            .last()
            .and_then(|v| v.downcast::<NSTextField>().ok());
        if let Some(count) = count {
            let noun = if shown == 1 { "task" } else { "tasks" };
            count.setStringValue(&NSString::from_str(&format!("{shown} {noun}")));
            // Without a filter the tiles already say how many there are.
            count.setHidden(!narrowed);
        }
    }

    fn bar_button(&self, title: &str, command: &str, tip: &str) -> Retained<NSButton> {
        let button = widgets::button(title, None, command, self);
        unsafe { button.setAction(Some(sel!(filterButton:))) };
        button.setBezelStyle(NSBezelStyle::AccessoryBarAction);
        button.setToolTip(Some(&NSString::from_str(tip)));
        button
    }

    /// Column, operator, value and a remove button.
    fn token(&self, index: usize, rule: &Rule) -> Retained<NSBox> {
        let part = |title: &str, key: &str, tip: &str| {
            let button = self.bar_button(title, &format!("{key}={index}"), tip);
            button.setBordered(false);
            button
        };
        let column = part(rule.column.title(), "column", "Change the field");
        column.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        let operator = part(rule.operator.title(), "operator", "Change the condition");
        operator.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
        let value: Retained<NSView> = if rule.column.choosable() {
            let button = part(&summary(rule), "value", "Choose values");
            if let [only] = rule.choices().as_slice()
                && let Some(icon) = value_icon(rule.column, only)
            {
                button.setImage(Some(&icon));
                button.setImagePosition(NSCellImagePosition::ImageLeading);
            }
            button.into_super().into_super()
        } else {
            let field =
                NSTextField::textFieldWithString(&NSString::from_str(&rule.value), self.mtm());
            field.setPlaceholderString(Some(&NSString::from_str(rule.column.hint())));
            field.setControlSize(NSControlSize::Small);
            field.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            field.setBordered(false);
            field.setDrawsBackground(false);
            field.setFocusRingType(NSFocusRingType::None);
            field.setIdentifier(Some(&NSString::from_str(&format!("rule{SEP}{index}"))));
            unsafe { field.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(self))) };
            widgets::pin(&[field.widthAnchor().constraintEqualToConstant(110.0)]);
            field.into_super().into_super()
        };
        let remove = part("", "remove", "Remove this filter");
        self.boxed(&[&column, &operator, &value], &remove)
    }

    /// The text the list is narrowed to; clicking it changes the text.
    fn search_token(&self, search: &str) -> Retained<NSBox> {
        let text = self.bar_button(&format!("“{search}”"), "search", "Change the text (⌘F)");
        text.setBordered(false);
        text.setImage(widgets::symbol("magnifyingglass").as_deref());
        text.setImagePosition(NSCellImagePosition::ImageLeading);
        let remove = self.bar_button("", "unsearch", "Remove this filter");
        remove.setBordered(false);
        self.boxed(&[&text], &remove)
    }

    /// Parts of one filter and its remove button on a shared background.
    fn boxed(&self, parts: &[&NSView], remove: &NSButton) -> Retained<NSBox> {
        remove.setImage(widgets::symbol("xmark").as_deref());
        remove.setImagePosition(NSCellImagePosition::ImageOnly);
        remove.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        let parts: Vec<&NSView> = parts
            .iter()
            .copied()
            .chain([&**remove as &NSView])
            .collect();
        let row = NSStackView::stackViewWithViews(&NSArray::from_slice(&parts), self.mtm());
        row.setSpacing(8.0);
        // Spare width belongs to the bar, not to a token.
        row.setHuggingPriority_forOrientation(999.0, NSLayoutConstraintOrientation::Horizontal);
        row.setTranslatesAutoresizingMaskIntoConstraints(false);
        let token = NSBox::new(self.mtm());
        token.setBoxType(NSBoxType::Custom);
        token.setTitlePosition(NSTitlePosition::NoTitle);
        token.setContentViewMargins(objc2_foundation::NSSize::new(0.0, 0.0));
        token.setCornerRadius(6.0);
        token.setBorderColor(&NSColor::separatorColor());
        token.setFillColor(&NSColor::quaternarySystemFillColor());
        if let Some(content) = token.contentView() {
            content.addSubview(&row);
            widgets::pin(&[
                row.leadingAnchor()
                    .constraintEqualToAnchor_constant(&content.leadingAnchor(), 8.0),
                row.trailingAnchor()
                    .constraintEqualToAnchor_constant(&content.trailingAnchor(), -6.0),
                row.centerYAnchor()
                    .constraintEqualToAnchor(&content.centerYAnchor()),
                token.heightAnchor().constraintEqualToConstant(24.0),
                // The content view does not size its box by itself.
                token
                    .widthAnchor()
                    .constraintEqualToAnchor_constant(&row.widthAnchor(), 16.0),
            ]);
        }
        token
    }
}

/// Tells whether the bar has to be rebuilt.
fn signature(rules: &[Rule], search: &str) -> String {
    format!("{rules:?}{search}")
}

fn drop_down(menu: &NSMenu, under: &NSView) {
    let y = if under.isFlipped() {
        under.bounds().size.height + 4.0
    } else {
        -4.0
    };
    menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(0.0, y), Some(under));
}
