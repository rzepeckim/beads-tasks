//! The inspector: editable properties, text sections, relations and history,
//! all made of stock controls.

use super::choices::{self, Choice};
use super::{Controller, widgets};
use crate::edit::Text;
use crate::model::{Event, EventKind, Issue, Snapshot, timeline};
use crate::time;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSDate, NSDateFormatter, NSRect, NSSize, NSString, ns_string};

pub fn status_label(status: &str) -> &str {
    match status {
        "in_progress" => "in progress",
        "closed" => "done",
        other => other,
    }
}

/// Capitalised form for menus.
pub fn status_name(status: &str) -> String {
    let label = status_label(status);
    let mut letters = label.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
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

/// Day only, for due and defer dates.
pub fn day(iso: &str) -> String {
    format_local(iso, "yyyy-MM-dd")
}

/// Compact form for the table.
pub fn short_date_time(iso: &str) -> String {
    format_local(iso, "MM-dd HH:mm")
}

/// What the inspector has to show.
pub struct Content<'a> {
    pub snapshot: &'a Snapshot,
    pub issue: &'a Issue,
    pub editing: Option<Text>,
    /// Unsaved text of the section being edited and of the comment box.
    pub draft: Option<String>,
    pub comment: String,
}

/// Controls whose text the controller reads back later.
#[derive(Default)]
pub struct Fields {
    pub title: Option<Retained<NSTextField>>,
    pub editor: Option<Retained<NSTextView>>,
    pub comment: Option<Retained<NSTextField>>,
}

fn secondary() -> Retained<NSColor> {
    NSColor::secondaryLabelColor()
}

fn separator(c: &Controller) -> Retained<NSBox> {
    let line = NSBox::initWithFrame(NSBox::alloc(c.mtm()), rect(100.0, 1.0));
    line.setBoxType(NSBoxType::Separator);
    line
}

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(Default::default(), NSSize::new(width, height))
}

/// An editable field; `key` tells the delegate what was edited.
fn field(value: &str, placeholder: &str, key: &str, c: &Controller) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(&NSString::from_str(value), c.mtm());
    field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
    field.setIdentifier(Some(&NSString::from_str(key)));
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(c))) };
    widgets::shrinkable(&field);
    field
}

fn popup(choices: Vec<Choice>, action: Sel, c: &Controller) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(c.mtm()),
        rect(160.0, 24.0),
        false,
    );
    popup.setBordered(false);
    popup.setControlSize(NSControlSize::Small);
    popup.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    let Some(menu) = popup.menu() else {
        return popup;
    };
    let mut selected = 0;
    for (index, choice) in choices.into_iter().enumerate() {
        let item = widgets::menu_item(&choice.title, action, &choice.command, c);
        if let Some((name, color)) = &choice.icon {
            item.setImage(widgets::tinted(name, color).as_deref());
        }
        if choice.current {
            selected = index;
        }
        menu.addItem(&item);
    }
    popup.selectItemAtIndex(selected as isize);
    widgets::shrinkable(&popup);
    popup
}

fn properties(content: &Content, c: &Controller) -> Retained<NSGridView> {
    let Content {
        snapshot, issue, ..
    } = content;
    let sprints: Vec<String> = snapshot.sprints().into_iter().map(|s| s.label).collect();
    let action = sel!(applyToShown:);
    let date = |iso: &str| {
        if iso.is_empty() {
            String::new()
        } else {
            day(iso)
        }
    };

    let assignee = field(
        &issue.assignee,
        "Unassigned",
        &format!("assignee\u{1f}{}", issue.id),
        c,
    );
    let labels: Vec<Retained<NSString>> = issue
        .labels
        .iter()
        .filter(|l| !l.starts_with("sprint-"))
        .map(|l| NSString::from_str(l))
        .collect();
    let tokens = NSTokenField::initWithFrame(NSTokenField::alloc(c.mtm()), NSRect::ZERO);
    let objects = NSArray::from_retained_slice(&labels);
    let objects: &AnyObject = objects.as_ref();
    unsafe { tokens.setObjectValue(Some(objects)) };
    tokens.setPlaceholderString(Some(ns_string!("Add labels")));
    tokens.setIdentifier(Some(&NSString::from_str(&format!(
        "labels\u{1f}{}",
        issue.id
    ))));
    unsafe { tokens.setDelegate(Some(ProtocolObject::from_ref(c))) };
    widgets::shrinkable(&tokens);
    for input in [&*assignee, &*tokens] {
        input.setBordered(false);
        input.setBezeled(false);
        input.setDrawsBackground(false);
        input.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    }

    let rows: [(&str, Retained<NSView>); 9] = [
        (
            "Status",
            popup(choices::statuses(&issue.status), action, c)
                .into_super()
                .into_super()
                .into_super(),
        ),
        (
            "Priority",
            popup(choices::priorities(Some(issue.priority)), action, c)
                .into_super()
                .into_super()
                .into_super(),
        ),
        (
            "Type",
            popup(choices::types(&issue.issue_type), action, c)
                .into_super()
                .into_super()
                .into_super(),
        ),
        (
            "Sprint",
            popup(
                choices::sprints(&sprints, Snapshot::sprint_label(issue)),
                action,
                c,
            )
            .into_super()
            .into_super()
            .into_super(),
        ),
        ("Assignee", assignee.into_super().into_super()),
        ("Labels", tokens.into_super().into_super().into_super()),
        (
            "Estimate",
            popup(
                choices::estimates(issue.estimated_minutes.unwrap_or(0)),
                action,
                c,
            )
            .into_super()
            .into_super()
            .into_super(),
        ),
        (
            "Due",
            popup(choices::dates("due", &date(&issue.due_at)), action, c)
                .into_super()
                .into_super()
                .into_super(),
        ),
        (
            "Deferred until",
            popup(
                choices::dates("defer", &date(&issue.defer_until)),
                action,
                c,
            )
            .into_super()
            .into_super()
            .into_super(),
        ),
    ];
    let grid_rows: Vec<Retained<NSArray<NSView>>> = rows
        .into_iter()
        .map(|(name, control)| {
            let name = widgets::label(name, 12.0, &secondary(), c);
            let name: Retained<NSView> = name.into_super().into_super();
            NSArray::from_retained_slice(&[name, control])
        })
        .collect();
    let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&grid_rows), c.mtm());
    grid.setRowSpacing(6.0);
    grid.setColumnSpacing(12.0);
    grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
    grid.columnAtIndex(0).setWidth(92.0);
    grid.columnAtIndex(1)
        .setXPlacement(NSGridCellPlacement::Fill);
    grid
}

fn section(text: Text, content: &Content, into: &NSStackView, fields: &mut Fields, c: &Controller) {
    let editing = content.editing == Some(text);
    let value = text.of(content.issue);
    let name = widgets::label(text.title(), 11.0, &secondary(), c);
    name.setFont(Some(&NSFont::boldSystemFontOfSize(11.0)));
    if editing {
        widgets::add_wide(into, &name);
        let scroll = NSTextView::scrollableTextView(c.mtm());
        let view = scroll
            .documentView()
            .and_then(|v| v.downcast::<NSTextView>().ok())
            .expect("scrollableTextView has a text view");
        view.setRichText(false);
        view.setAllowsUndo(true);
        view.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        view.setTextContainerInset(NSSize::new(4.0, 6.0));
        view.setString(&NSString::from_str(
            content.draft.as_deref().unwrap_or(value),
        ));
        view.setDelegate(Some(ProtocolObject::from_ref(c)));
        scroll.setBorderType(NSBorderType::BezelBorder);
        widgets::pin(&[scroll.heightAnchor().constraintEqualToConstant(200.0)]);
        widgets::add_wide(into, &scroll);

        let cancel = widgets::button("Cancel", None, "cancel", c);
        cancel.setKeyEquivalent(ns_string!("\u{1b}"));
        let save = widgets::button("Save", None, "save", c);
        save.setKeyEquivalent(ns_string!("\r"));
        save.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        save.setToolTip(Some(ns_string!("⌘↩")));
        save.setBezelColor(Some(&NSColor::controlAccentColor()));
        into.addArrangedSubview(&widgets::row(&[&save, &cancel], 8.0, c));
        fields.editor = Some(view);
        return;
    }
    let edit = widgets::link("", Some("pencil"), &format!("edit={}", text.flag()), c);
    let what = NSString::from_str(&format!("Edit {}", text.title().to_lowercase()));
    edit.setToolTip(Some(&what));
    edit.setAccessibilityLabel(Some(&what));
    widgets::add_wide(into, &widgets::row(&[&name, &edit], 8.0, c));
    widgets::add_wide(into, &widgets::paragraph(value.trim_end(), c));
}

fn relations(content: &Content, into: &NSStackView, c: &Controller) {
    let Content {
        snapshot, issue, ..
    } = content;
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
        if ids.is_empty() {
            continue;
        }
        let title = widgets::label(&format!("{name} ({})", ids.len()), 11.0, &secondary(), c);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(11.0)));
        widgets::add_wide(into, &title);
        for id in ids {
            into.addArrangedSubview(&task_link(snapshot, id, c));
        }
    }
}

fn task_link(snapshot: &Snapshot, id: &str, c: &Controller) -> Retained<NSButton> {
    let target = snapshot.get(id);
    let title = target.map_or_else(|| id.to_string(), |i| format!("{id}  {}", i.title));
    let button = widgets::link(&title, None, &format!("open={id}"), c);
    button.setContentTintColor(Some(&NSColor::labelColor()));
    button.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    if let Some(issue) = target {
        let (icon, color) = choices::status_icon(&issue.status, snapshot.is_blocked(id));
        button.setImage(widgets::tinted(icon, &color).as_deref());
        button.setImagePosition(NSCellImagePosition::ImageLeading);
    }
    button
}

fn event_look(event: &Event) -> (&'static str, Retained<NSColor>, String) {
    let by = |verb: &str| {
        if event.author.is_empty() {
            verb.to_string()
        } else {
            format!("{verb} by {}", event.author)
        }
    };
    match event.kind {
        EventKind::Created => ("plus.circle", secondary(), by("Created")),
        EventKind::Started => (
            "circle.lefthalf.filled",
            NSColor::systemBlueColor(),
            by("Started"),
        ),
        EventKind::Comment => ("text.bubble", secondary(), by("Comment")),
        EventKind::Updated => ("pencil.circle", secondary(), "Updated".into()),
        EventKind::Closed => (
            "checkmark.circle.fill",
            NSColor::systemGreenColor(),
            "Done".into(),
        ),
        EventKind::Deferred => ("moon.zzz", secondary(), "Deferred until".into()),
        EventKind::Due => ("calendar", NSColor::systemOrangeColor(), "Due".into()),
    }
}

const RAIL: f64 = 18.0;

/// The stretch of the rail between two events, with the time it stands for.
fn gap(text: &str, c: &Controller) -> Retained<NSStackView> {
    let line = NSBox::initWithFrame(NSBox::alloc(c.mtm()), rect(1.0, 22.0));
    line.setBoxType(NSBoxType::Custom);
    line.setBorderWidth(0.0);
    line.setFillColor(&NSColor::separatorColor());
    let holder = NSView::initWithFrame(NSView::alloc(c.mtm()), rect(RAIL, 22.0));
    line.setTranslatesAutoresizingMaskIntoConstraints(false);
    holder.addSubview(&line);
    widgets::pin(&[
        holder.widthAnchor().constraintEqualToConstant(RAIL),
        holder.heightAnchor().constraintEqualToConstant(22.0),
        line.widthAnchor().constraintEqualToConstant(1.5),
        line.centerXAnchor()
            .constraintEqualToAnchor(&holder.centerXAnchor()),
        line.topAnchor()
            .constraintEqualToAnchor(&holder.topAnchor()),
        line.bottomAnchor()
            .constraintEqualToAnchor(&holder.bottomAnchor()),
    ]);
    let text = widgets::label(text, 11.0, &NSColor::tertiaryLabelColor(), c);
    widgets::row(&[&holder, &text], 8.0, c)
}

fn history(content: &Content, into: &NSStackView, fields: &mut Fields, c: &Controller) {
    let issue = content.issue;
    let now = time::now();
    let title = widgets::label("Activity", 13.0, &NSColor::labelColor(), c);
    title.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
    widgets::add_wide(into, &title);
    let mut totals = Vec::new();
    if let Some(spent) = issue.elapsed(now) {
        let name = if issue.status == "closed" {
            "Worked"
        } else {
            "In progress for"
        };
        totals.push(format!("{name} {}", time::duration(spent)));
    }
    if let (Some(from), Some(to)) = (
        time::parse(&issue.created_at),
        time::parse(&issue.closed_at),
    ) {
        totals.push(format!("created to done {}", time::duration(to - from)));
    }
    if !totals.is_empty() {
        let totals = widgets::label(&totals.join("  ·  "), 11.0, &secondary(), c);
        widgets::add_wide(into, &totals);
    }

    // The comment box sits above the list, next to the newest entry.
    let comment = field(&content.comment, "Leave a comment…", "comment", c);
    let send = widgets::button("", Some("arrow.up.circle.fill"), "comment", c);
    send.setBordered(false);
    send.setToolTip(Some(ns_string!("Send comment (↩)")));
    widgets::add_wide(into, &widgets::row(&[&comment, &send], 6.0, c));
    fields.comment = Some(comment);

    // Newest first.
    let mut events = timeline(issue);
    events.reverse();
    let list = widgets::column(0.0, c);
    if issue.status == "in_progress"
        && let Some(last) = events.first().map(|e| e.at)
        && last <= now
    {
        list.addArrangedSubview(&gap(&format!("{} ago", time::duration(now - last)), c));
    }
    let mut newer: Option<i64> = None;
    for event in events {
        if let Some(above) = newer {
            let text = if above > now {
                format!("in {}", time::duration(above - now))
            } else {
                format!("{} later", time::duration(above - event.at))
            };
            list.addArrangedSubview(&gap(&text, c));
        }
        newer = Some(event.at);

        let (icon, color, name) = event_look(&event);
        let image = NSImageView::initWithFrame(NSImageView::alloc(c.mtm()), rect(RAIL, RAIL));
        image.setImage(widgets::tinted(icon, &color).as_deref());
        widgets::pin(&[image.widthAnchor().constraintEqualToConstant(RAIL)]);
        let name = widgets::label(&name, 12.0, &NSColor::labelColor(), c);
        let when = match event.kind {
            EventKind::Deferred | EventKind::Due => day(&event.iso),
            _ => date_time(&event.iso),
        };
        let when = widgets::label(&when, 11.0, &secondary(), c);
        widgets::add_wide(&list, &widgets::row(&[&image, &name, &when], 8.0, c));
        if !event.text.trim().is_empty() {
            let body = widgets::paragraph(event.text.trim_end(), c);
            body.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            let indent = widgets::column(0.0, c);
            indent.setEdgeInsets(objc2_foundation::NSEdgeInsets {
                top: 4.0,
                left: RAIL + 8.0,
                bottom: 0.0,
                right: 0.0,
            });
            indent.addArrangedSubview(&body);
            widgets::pin(&[body
                .widthAnchor()
                .constraintEqualToAnchor_constant(&indent.widthAnchor(), -(RAIL + 8.0))]);
            widgets::add_wide(&list, &indent);
        }
    }
    widgets::add_wide(into, &list);
}

pub fn render(content: &Content, c: &Controller) -> (Retained<NSStackView>, Fields) {
    let mut fields = Fields::default();
    let issue = content.issue;
    let stack = widgets::column(8.0, c);

    let id = widgets::label(&issue.id, 11.0, &secondary(), c);
    id.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(11.0, 0.0)));
    let copy = widgets::link("", Some("doc.on.doc"), "copy-id", c);
    copy.setToolTip(Some(ns_string!("Copy ID (⇧⌘C)")));
    let delete = widgets::link("", Some("trash"), "delete", c);
    delete.setToolTip(Some(ns_string!("Delete (⌘⌫)")));
    stack.addArrangedSubview(&widgets::row(&[&id, &copy, &delete], 8.0, c));

    let title = field(
        &issue.title,
        "Title",
        &format!("title\u{1f}{}", issue.id),
        c,
    );
    title.setFont(Some(&NSFont::boldSystemFontOfSize(17.0)));
    title.setBordered(false);
    title.setBezeled(false);
    title.setDrawsBackground(false);
    title.setUsesSingleLineMode(false);
    title.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    title.setMaximumNumberOfLines(0);
    widgets::add_wide(&stack, &title);
    fields.title = Some(title);

    widgets::add_wide(&stack, &properties(content, c));
    widgets::add_wide(&stack, &separator(c));

    let mut missing = Vec::new();
    for text in Text::ALL {
        if text.of(issue).trim().is_empty() && content.editing != Some(text) {
            let add = widgets::link(
                text.title(),
                Some("plus"),
                &format!("edit={}", text.flag()),
                c,
            );
            missing.push(add);
        } else {
            section(text, content, &stack, &mut fields, c);
        }
    }
    // Two per line, so the buttons never force the pane wider.
    for pair in missing.chunks(2) {
        let views: Vec<&NSView> = pair
            .iter()
            .map(|b| {
                let view: &NSView = b;
                view
            })
            .collect();
        stack.addArrangedSubview(&widgets::row(&views, 14.0, c));
    }
    if !issue.close_reason.trim().is_empty() {
        let name = widgets::label("Close reason", 11.0, &secondary(), c);
        widgets::add_wide(&stack, &name);
        widgets::add_wide(
            &stack,
            &widgets::paragraph(issue.close_reason.trim_end(), c),
        );
    }
    relations(content, &stack, c);
    widgets::add_wide(&stack, &separator(c));
    history(content, &stack, &mut fields, c);
    (stack, fields)
}

/// Bulk editing of a multiple selection.
pub fn render_many(snapshot: &Snapshot, ids: &[String], c: &Controller) -> Retained<NSStackView> {
    let issues: Vec<&Issue> = ids.iter().filter_map(|id| snapshot.get(id)).collect();
    let stack = widgets::column(8.0, c);
    let title = widgets::label(
        &format!("{} tasks selected", issues.len()),
        17.0,
        &NSColor::labelColor(),
        c,
    );
    widgets::add_wide(&stack, &title);
    let now = time::now();
    let spent: i64 = issues.iter().filter_map(|i| i.elapsed(now)).sum();
    if spent > 0 {
        let total = format!("Total time {}", time::duration(spent));
        widgets::add_wide(&stack, &widgets::label(&total, 12.0, &secondary(), c));
    }

    // Pull-down buttons: there is no single current value to show.
    let sprints: Vec<String> = snapshot.sprints().into_iter().map(|s| s.label).collect();
    for (name, list) in [
        ("Set status", choices::statuses("")),
        ("Set priority", choices::priorities(None)),
        ("Move to sprint", choices::sprints(&sprints, Some(""))),
    ] {
        let popup = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(c.mtm()),
            rect(160.0, 24.0),
            true,
        );
        popup.addItemWithTitle(&NSString::from_str(name));
        if let Some(menu) = popup.menu() {
            for choice in list {
                let item =
                    widgets::menu_item(&choice.title, sel!(applyToShown:), &choice.command, c);
                if let Some((icon, color)) = &choice.icon {
                    item.setImage(widgets::tinted(icon, color).as_deref());
                }
                menu.addItem(&item);
            }
        }
        stack.addArrangedSubview(&popup);
    }
    widgets::add_wide(&stack, &separator(c));
    for issue in issues {
        stack.addArrangedSubview(&task_link(snapshot, &issue.id, c));
    }
    stack
}

pub fn placeholder(text: &str, c: &Controller) -> Retained<NSStackView> {
    let stack = widgets::column(8.0, c);
    widgets::add_wide(&stack, &widgets::label(text, 13.0, &secondary(), c));
    stack
}
