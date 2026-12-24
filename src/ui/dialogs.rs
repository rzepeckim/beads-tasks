//! Modal questions, all `NSAlert` with a stock accessory view.

use super::{Controller, choices, widgets};
use crate::time;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSCalendar, NSDate, NSPoint, NSRect, NSSize, NSString, ns_string};

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
}

fn alert(title: &str, detail: &str, c: &Controller) -> Retained<NSAlert> {
    let alert = NSAlert::new(c.mtm());
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(detail));
    alert
}

/// Runs the alert with a confirming and a cancelling button.
fn ask(alert: &NSAlert, verb: &str) -> bool {
    alert.addButtonWithTitle(&NSString::from_str(verb));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    alert.runModal() == NSAlertFirstButtonReturn
}

pub fn error(title: &str, detail: &str, c: &Controller) {
    alert(title, detail, c).runModal();
}

pub fn confirm(title: &str, detail: &str, verb: &str, c: &Controller) -> bool {
    let alert = alert(title, detail, c);
    alert.setAlertStyle(NSAlertStyle::Critical);
    ask(&alert, verb)
}

fn input(placeholder: &str, frame: NSRect, c: &Controller) -> Retained<NSTextField> {
    let field = NSTextField::initWithFrame(NSTextField::alloc(c.mtm()), frame);
    field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
    field
}

/// The reason for closing, or `None` when cancelled.
pub fn close_reason(count: usize, detail: &str, c: &Controller) -> Option<String> {
    let title = if count == 1 {
        "Mark as done".to_string()
    } else {
        format!("Mark {count} tasks as done")
    };
    let alert = alert(&title, detail, c);
    let field = input("What was done (optional)", rect(320.0, 24.0), c);
    alert.setAccessoryView(Some(&field));
    alert.window().setInitialFirstResponder(Some(&field));
    ask(&alert, "Done").then(|| field.stringValue().to_string().trim().to_string())
}

fn iso(date: &NSDate) -> String {
    let day = NSCalendar::currentCalendar().startOfDayForDate(date);
    time::format(day.timeIntervalSince1970() as i64)
}

pub fn days_ahead(days: i64) -> String {
    iso(&NSDate::dateWithTimeIntervalSinceNow(
        (days * 86_400) as f64,
    ))
}

pub fn pick_date(c: &Controller) -> Option<String> {
    let alert = alert("Pick a date", "", c);
    let picker = NSDatePicker::initWithFrame(NSDatePicker::alloc(c.mtm()), rect(140.0, 150.0));
    picker.setDatePickerStyle(NSDatePickerStyle::ClockAndCalendar);
    picker.setDatePickerElements(NSDatePickerElementFlags::YearMonthDay);
    picker.setDateValue(&NSDate::now());
    alert.setAccessoryView(Some(&picker));
    ask(&alert, "Set Date").then(|| iso(&picker.dateValue()))
}

fn menu_of(list: &[choices::Choice], c: &Controller) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(c.mtm()),
        rect(110.0, 24.0),
        false,
    );
    let mut selected = 0;
    if let Some(menu) = popup.menu() {
        for (index, choice) in list.iter().enumerate() {
            // Only the selection is read, so the items need no real action.
            let item = widgets::menu_item(&choice.title, sel!(noAction:), &choice.command, c);
            unsafe { item.setTarget(None) };
            unsafe { item.setAction(None) };
            if let Some((name, color)) = &choice.icon {
                item.setImage(widgets::tinted(name, color).as_deref());
            }
            if choice.current {
                selected = index;
            }
            menu.addItem(&item);
        }
    }
    popup.setAutoenablesItems(false);
    popup.selectItemAtIndex(selected as isize);
    popup
}

fn value(popup: &NSPopUpButton, list: &[choices::Choice]) -> String {
    let index = popup.indexOfSelectedItem().max(0) as usize;
    list.get(index)
        .and_then(|c| c.command.split_once('='))
        .map(|(_, v)| v.to_string())
        .unwrap_or_default()
}

/// The `bd create` arguments, or `None` when cancelled or left without a title.
pub fn new_task(sprints: &[String], sprint: Option<&str>, c: &Controller) -> Option<Vec<String>> {
    let alert = alert("New task", "", c);
    let view = NSView::initWithFrame(NSView::alloc(c.mtm()), rect(380.0, 190.0));

    let title = input("Title", rect(380.0, 24.0), c);
    title.setFrameOrigin(NSPoint::new(0.0, 166.0));
    view.addSubview(&title);

    let scroll = NSTextView::scrollableTextView(c.mtm());
    scroll.setFrame(rect(380.0, 124.0));
    scroll.setFrameOrigin(NSPoint::new(0.0, 34.0));
    scroll.setBorderType(NSBorderType::BezelBorder);
    let description = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
        .expect("scrollableTextView has a text view");
    description.setRichText(false);
    description.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    view.addSubview(&scroll);

    let types = choices::types("task");
    let priorities = choices::priorities(Some(2));
    let sprint_list = choices::sprints(sprints, sprint);
    let popups = [
        (menu_of(&types, c), 0.0),
        (menu_of(&priorities, c), 128.0),
        (menu_of(&sprint_list, c), 256.0),
    ];
    for (popup, x) in &popups {
        popup.setFrame(NSRect::new(NSPoint::new(*x, 0.0), NSSize::new(124.0, 24.0)));
        view.addSubview(popup);
    }
    alert.setAccessoryView(Some(&view));
    alert.window().setInitialFirstResponder(Some(&title));
    if !ask(&alert, "Create") {
        return None;
    }
    let name = title.stringValue().to_string().trim().to_string();
    if name.is_empty() {
        return None;
    }
    let mut command = vec![
        "create".to_string(),
        format!("--title={name}"),
        format!("--type={}", value(&popups[0].0, &types)),
        format!("--priority={}", value(&popups[1].0, &priorities)),
        "--silent".to_string(),
    ];
    let text = description.string().to_string();
    if !text.trim().is_empty() {
        command.push(format!("--description={}", text.trim_end()));
    }
    let label = value(&popups[2].0, &sprint_list);
    if !label.is_empty() {
        command.push(format!("--labels={label}"));
    }
    Some(command)
}
