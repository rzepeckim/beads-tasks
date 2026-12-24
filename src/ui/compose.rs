//! The sheet that creates a task, a bug, an epic or a whole new sprint.

use super::{Controller, choices, dialogs, views, widgets};
use crate::edit;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::*;

/// What the "+" menu offers: (title, type passed to bd, symbol).
pub const KINDS: [(&str, &str, &str); 6] = [
    ("Task", "task", "checkmark.circle"),
    ("Bug", "bug", "ladybug"),
    ("Feature", "feature", "sparkles"),
    ("Chore", "chore", "wrench.and.screwdriver"),
    ("Epic", "epic", "mountain.2"),
    ("Decision", "decision", "signpost.right"),
];

const NEW_SPRINT: &str = "new";
const WIDTH: f64 = 560.0;

pub struct Form {
    window: Retained<NSWindow>,
    grid: Retained<NSGridView>,
    /// Height of the scrolling area around the grid, capped to the screen.
    height: Retained<NSLayoutConstraint>,
    title: Retained<NSTextField>,
    description: Retained<NSTextView>,
    kind: Retained<NSPopUpButton>,
    priority: Retained<NSPopUpButton>,
    sprint: Retained<NSPopUpButton>,
    sprint_name: Retained<NSTextField>,
    move_picked: Retained<NSButton>,
    assignee: Retained<NSTextField>,
    labels: Retained<NSTextField>,
    acceptance: Retained<NSTextView>,
    design: Retained<NSTextView>,
    notes: Retained<NSTextView>,
    estimate: Retained<NSPopUpButton>,
    due: Retained<NSTextField>,
    defer: Retained<NSTextField>,
    parent: Retained<NSTextField>,
    depends: Retained<NSTextField>,
    more: Retained<NSButton>,
    /// Indices of the rows behind the "Other fields" disclosure.
    hidden_rows: std::ops::Range<isize>,
    sprint_rows: std::ops::Range<isize>,
    sprints: Vec<choices::Choice>,
    kinds: Vec<choices::Choice>,
    priorities: Vec<choices::Choice>,
    estimates: Vec<choices::Choice>,
    picked: Vec<String>,
    project: std::path::PathBuf,
}

/// `sprint-` label for what was typed: lower case, words joined with dashes.
pub fn sprint_label(name: &str) -> Option<String> {
    let slug = name
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '_'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = slug.strip_prefix("sprint-").unwrap_or(&slug);
    (!slug.is_empty() && slug != "sprint").then(|| format!("sprint-{slug}"))
}

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
}

impl Controller {
    /// Opens the sheet for a new item of `kind`; `"sprint"` starts a sprint.
    pub(super) fn compose(&self, kind: &str) {
        if self.ivars().form.borrow().is_some() {
            return;
        }
        let Some(project) = self.current_project() else {
            return;
        };
        let (sprints, sprint, picked) = {
            let state = self.ivars().state.borrow();
            let Some(snapshot) = state.snapshot() else {
                return;
            };
            let sprints: Vec<String> = snapshot.sprints().into_iter().map(|s| s.label).collect();
            (sprints, state.sprint.clone(), state.picked.clone())
        };
        let new_sprint = kind == "sprint";
        let kind = if new_sprint { "task" } else { kind };
        let mtm = self.mtm();

        let field = |placeholder: &str| {
            let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(400.0, 24.0));
            field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
            field
        };
        let area = |height: f64| {
            let scroll = NSTextView::scrollableTextView(mtm);
            scroll.setBorderType(NSBorderType::BezelBorder);
            let text = scroll
                .documentView()
                .and_then(|v| v.downcast::<NSTextView>().ok())
                .expect("scrollableTextView has a text view");
            text.setRichText(false);
            text.setAllowsUndo(true);
            text.setFont(Some(&NSFont::systemFontOfSize(13.0)));
            scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
            widgets::pin(&[scroll.heightAnchor().constraintEqualToConstant(height)]);
            (scroll, text)
        };

        let title = field("What needs to be done?");
        title.setFont(Some(&NSFont::systemFontOfSize(15.0)));
        let (description_box, description) = area(96.0);
        let kinds = choices::types(kind);
        let priorities = choices::priorities(Some(2));
        let chosen = (!new_sprint).then_some(sprint.as_deref()).flatten();
        let mut sprint_list = choices::sprints(&sprints, chosen);
        sprint_list.push(choices::Choice {
            title: "New sprint…".into(),
            command: format!("sprint={NEW_SPRINT}"),
            icon: None,
            current: new_sprint,
        });
        if new_sprint {
            sprint_list[0].current = false;
        }
        let estimates = choices::estimates(0);
        let kind_popup = dialogs::menu_of(&kinds, self);
        let priority_popup = dialogs::menu_of(&priorities, self);
        let sprint_popup = dialogs::menu_of(&sprint_list, self);
        let estimate_popup = dialogs::menu_of(&estimates, self);
        unsafe {
            sprint_popup.setTarget(Some(self));
            sprint_popup.setAction(Some(sel!(formSprintChanged:)));
        }
        let sprint_name = field("Sprint name, for example s04");
        let move_picked = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(&match picked.len() {
                    1 => "Also move the selected task".to_string(),
                    count => format!("Also move {count} selected tasks"),
                }),
                None,
                None,
                mtm,
            )
        };
        move_picked.setState(NSControlStateValueOff);
        let assignee = field("Name");
        let labels = field("Comma separated");
        let (acceptance_box, acceptance) = area(56.0);
        let (design_box, design) = area(56.0);
        let (notes_box, notes) = area(56.0);
        let due = field("tomorrow, +3d or 2027-01-15");
        let defer = field("Hide from the queue until");
        let parent = field("Task ID of the epic or parent");
        let depends = field("Task IDs this one waits for, comma separated");

        let empty: Retained<NSView> = NSGridCell::emptyContentView(mtm);
        let grid = NSGridView::gridViewWithNumberOfColumns_rows(2, 0, mtm);
        let row = |name: &str, view: &NSView| {
            let label = NSTextField::labelWithString(&NSString::from_str(name), mtm);
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            let views: [&NSView; 2] = [&label, view];
            grid.addRowWithViews(&NSArray::from_slice(&views));
        };
        row("Title", &title);
        row("Description", &description_box);
        row("Type", &kind_popup);
        row("Priority", &priority_popup);
        row("Sprint", &sprint_popup);
        let sprint_start = grid.numberOfRows();
        row("New sprint", &sprint_name);
        let note = NSTextField::wrappingLabelWithString(
            ns_string!("A sprint exists through its tasks, so this one is the first."),
            mtm,
        );
        note.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        row("", &note);
        row(
            "",
            if picked.is_empty() {
                &empty
            } else {
                &move_picked
            },
        );
        let sprint_rows = sprint_start..grid.numberOfRows();
        row("Assignee", &assignee);
        row("Labels", &labels);
        let more = unsafe {
            NSButton::buttonWithTitle_target_action(
                ns_string!("Other fields"),
                Some(self),
                Some(sel!(formMore:)),
                mtm,
            )
        };
        more.setBordered(false);
        more.setImage(widgets::symbol("chevron.right").as_deref());
        more.setImagePosition(NSCellImagePosition::ImageLeading);
        row("", &more);
        let start = grid.numberOfRows();
        row("Acceptance", &acceptance_box);
        row("Design", &design_box);
        row("Notes", &notes_box);
        row("Estimate", &estimate_popup);
        row("Due", &due);
        row("Defer until", &defer);
        row("Parent", &parent);
        row("Depends on", &depends);
        let hidden_rows = start..grid.numberOfRows();

        grid.setRowSpacing(10.0);
        grid.setColumnSpacing(12.0);
        grid.columnAtIndex(0)
            .setXPlacement(NSGridCellPlacement::Trailing);
        grid.columnAtIndex(1).setWidth(420.0);
        for index in hidden_rows.clone() {
            grid.rowAtIndex(index).setHidden(true);
        }
        for index in sprint_rows.clone() {
            let unused = picked.is_empty() && index == sprint_rows.end - 1;
            grid.rowAtIndex(index).setHidden(!new_sprint || unused);
        }
        // Only the wide controls stretch; popups keep their own width.
        let wide: [&NSView; 10] = [
            &title,
            &description_box,
            &sprint_name,
            &assignee,
            &labels,
            &acceptance_box,
            &design_box,
            &notes_box,
            &parent,
            &depends,
        ];
        for view in wide {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            widgets::pin(&[view.widthAnchor().constraintEqualToConstant(420.0)]);
        }
        for view in [&due, &defer] {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            widgets::pin(&[view.widthAnchor().constraintEqualToConstant(220.0)]);
        }

        let heading = NSTextField::labelWithString(
            &NSString::from_str(&match new_sprint {
                true => "New Sprint".to_string(),
                false => format!(
                    "New {}",
                    KINDS.iter().find(|k| k.1 == kind).map_or("Task", |k| k.0)
                ),
            }),
            mtm,
        );
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(17.0)));
        let button = |title: &str, action| unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(self),
                Some(action),
                mtm,
            )
        };
        let create = button("Create", sel!(formCreate:));
        // Return belongs to the text areas, so creating takes ⌘Return.
        create.setKeyEquivalent(ns_string!("\r"));
        create.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        create.setBezelColor(Some(&NSColor::controlAccentColor()));
        let cancel = button("Cancel", sel!(formCancel:));
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        let shortcut = NSTextField::labelWithString(ns_string!("⌘↩ to create"), mtm);
        shortcut.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        shortcut.setTextColor(Some(&NSColor::tertiaryLabelColor()));

        // SAFETY: kept alive in `Ivars` until the sheet is dismissed.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                rect(WIDTH, 400.0),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        // Quit must keep working while the sheet is open.
        window.setPreventsApplicationTerminationWhenModal(false);
        let content = window.contentView().expect("content view");
        // The fields scroll, so the buttons stay on screen however many show.
        let document = views::flipped(mtm);
        grid.setTranslatesAutoresizingMaskIntoConstraints(false);
        document.addSubview(&grid);
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(WIDTH, 300.0));
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&document));
        let height = scroll.heightAnchor().constraintEqualToConstant(300.0);
        let clip = scroll.contentView();
        widgets::pin(&[
            document
                .leadingAnchor()
                .constraintEqualToAnchor(&clip.leadingAnchor()),
            document
                .trailingAnchor()
                .constraintEqualToAnchor(&clip.trailingAnchor()),
            document
                .topAnchor()
                .constraintEqualToAnchor(&clip.topAnchor()),
            grid.topAnchor()
                .constraintEqualToAnchor_constant(&document.topAnchor(), 4.0),
            grid.leadingAnchor()
                .constraintEqualToAnchor_constant(&document.leadingAnchor(), 20.0),
            grid.bottomAnchor()
                .constraintEqualToAnchor_constant(&document.bottomAnchor(), -4.0),
            height.clone(),
        ]);

        // ⌘W leaves the sheet like Esc does.
        let close = button("", sel!(formCancel:));
        close.setKeyEquivalent(ns_string!("w"));
        close.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        close.setBordered(false);
        content.addSubview(&close);
        close.setFrame(rect(0.0, 0.0));

        let views: [&NSView; 5] = [&heading, &scroll, &shortcut, &cancel, &create];
        for view in views {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            content.addSubview(view);
        }
        widgets::pin(&[
            content.widthAnchor().constraintEqualToConstant(WIDTH),
            heading
                .topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 20.0),
            heading
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 20.0),
            scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&heading.bottomAnchor(), 12.0),
            scroll
                .leadingAnchor()
                .constraintEqualToAnchor(&content.leadingAnchor()),
            scroll
                .trailingAnchor()
                .constraintEqualToAnchor(&content.trailingAnchor()),
            create
                .topAnchor()
                .constraintEqualToAnchor_constant(&scroll.bottomAnchor(), 16.0),
            create
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&content.bottomAnchor(), -20.0),
            create
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -20.0),
            cancel
                .centerYAnchor()
                .constraintEqualToAnchor(&create.centerYAnchor()),
            cancel
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&create.leadingAnchor(), -8.0),
            shortcut
                .centerYAnchor()
                .constraintEqualToAnchor(&create.centerYAnchor()),
            shortcut
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 20.0),
        ]);

        *self.ivars().form.borrow_mut() = Some(std::rc::Rc::new(Form {
            window: window.clone(),
            grid,
            height,
            title: title.clone(),
            description,
            kind: kind_popup,
            priority: priority_popup,
            sprint: sprint_popup,
            sprint_name,
            move_picked,
            assignee,
            labels,
            acceptance,
            design,
            notes,
            estimate: estimate_popup,
            due,
            defer,
            parent,
            depends,
            more,
            hidden_rows,
            sprint_rows,
            sprints: sprint_list,
            kinds,
            priorities,
            estimates,
            picked,
            project,
        }));
        self.fit_form();
        window.setInitialFirstResponder(Some(&title));
        self.ui().window.beginSheet_completionHandler(&window, None);
        window.makeFirstResponder(Some(&title));
    }

    fn form(&self) -> Option<std::rc::Rc<Form>> {
        self.ivars().form.borrow().clone()
    }

    fn fit_form(&self) {
        if let Some(form) = self.form()
            && let Some(content) = form.window.contentView()
        {
            let screen = self.ui().window.screen();
            let limit = screen.map_or(800.0, |s| s.visibleFrame().size.height) - 220.0;
            form.height
                .setConstant((form.grid.fittingSize().height + 8.0).min(limit));
            content.layoutSubtreeIfNeeded();
            form.window.setContentSize(content.fittingSize());
        }
    }

    pub(super) fn form_more(&self) {
        let Some(form) = self.form() else {
            return;
        };
        let show = form.grid.rowAtIndex(form.hidden_rows.start).isHidden();
        for index in form.hidden_rows.clone() {
            form.grid.rowAtIndex(index).setHidden(!show);
        }
        let chevron = if show {
            "chevron.down"
        } else {
            "chevron.right"
        };
        form.more.setImage(widgets::symbol(chevron).as_deref());
        self.fit_form();
    }

    pub(super) fn form_sprint_changed(&self) {
        let Some(form) = self.form() else {
            return;
        };
        let new = dialogs::value(&form.sprint, &form.sprints) == NEW_SPRINT;
        for index in form.sprint_rows.clone() {
            let unused = form.picked.is_empty() && index == form.sprint_rows.end - 1;
            form.grid.rowAtIndex(index).setHidden(!new || unused);
        }
        self.fit_form();
        if new {
            form.window.makeFirstResponder(Some(&form.sprint_name));
        }
    }

    pub(super) fn close_form(&self) {
        let form = self.ivars().form.borrow_mut().take();
        if let Some(form) = form {
            self.ui().window.endSheet(&form.window);
            form.window.orderOut(None);
        }
    }

    pub(super) fn form_create(&self) {
        let Some(form) = self.form() else {
            return;
        };
        let text = |field: &NSTextField| field.stringValue().to_string().trim().to_string();
        let title = text(&form.title);
        if title.is_empty() {
            form.window.makeFirstResponder(Some(&form.title));
            NSBeep();
            return;
        }
        let mut label = dialogs::value(&form.sprint, &form.sprints);
        let started = label == NEW_SPRINT;
        if started {
            let Some(new) = sprint_label(&text(&form.sprint_name)) else {
                form.window.makeFirstResponder(Some(&form.sprint_name));
                NSBeep();
                return;
            };
            label = new;
        }
        let mut command = vec![
            "create".to_string(),
            format!("--title={title}"),
            format!("--type={}", dialogs::value(&form.kind, &form.kinds)),
            format!(
                "--priority={}",
                dialogs::value(&form.priority, &form.priorities)
            ),
            "--silent".to_string(),
        ];
        let mut add = |flag: &str, value: String| {
            if !value.trim().is_empty() {
                command.push(format!("--{flag}={}", value.trim_end()));
            }
        };
        add("description", form.description.string().to_string());
        add("acceptance", form.acceptance.string().to_string());
        add("design", form.design.string().to_string());
        add("notes", form.notes.string().to_string());
        add("assignee", text(&form.assignee));
        add("due", text(&form.due));
        add("defer", text(&form.defer));
        add("parent", text(&form.parent));
        let estimate = dialogs::value(&form.estimate, &form.estimates);
        add(
            "estimate",
            if estimate == "0" {
                String::new()
            } else {
                estimate
            },
        );
        add("deps", text(&form.depends).replace(' ', ""));
        let mut labels: Vec<String> = text(&form.labels)
            .split(',')
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if !label.is_empty() {
            labels.push(label.clone());
        }
        add("labels", labels.join(","));
        let movers = (started && form.move_picked.state() == NSControlStateValueOn)
            .then(|| form.picked.clone());
        let project = form.project.clone();
        self.close_form();
        self.create(project, command, title);
        if let Some(ids) = movers {
            self.change_each(&ids, "Move to New Sprint", |issue| {
                edit::Change::sprint(issue, Some(&label))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sprint_label;

    #[test]
    fn sprint_names_become_labels() {
        assert_eq!(sprint_label("S04").as_deref(), Some("sprint-s04"));
        assert_eq!(
            sprint_label(" Launch week ").as_deref(),
            Some("sprint-launch-week")
        );
        assert_eq!(sprint_label("sprint-7").as_deref(), Some("sprint-7"));
        assert_eq!(sprint_label("  --  "), None);
    }
}
