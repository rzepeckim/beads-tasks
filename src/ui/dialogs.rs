//! Modal questions, all `NSAlert` with a stock accessory view.

use super::{Controller, choices, widgets};
use crate::filter::{Column, Operator, Rule};
use crate::time;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{
    NSCalendar, NSDate, NSPoint, NSRect, NSSize, NSString, NSUserDefaults, ns_string,
};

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

pub fn menu_of(list: &[choices::Choice], c: &Controller) -> Retained<NSPopUpButton> {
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

pub fn value(popup: &NSPopUpButton, list: &[choices::Choice]) -> String {
    let index = popup.indexOfSelectedItem().max(0) as usize;
    list.get(index)
        .and_then(|c| c.command.split_once('='))
        .map(|(_, v)| v.to_string())
        .unwrap_or_default()
}

/// Asks once before changing several tasks at a time, unless switched off.
pub fn confirm_bulk(title: &str, c: &Controller) -> bool {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str("skipBulkConfirm");
    if defaults.boolForKey(&key) {
        return true;
    }
    let alert = alert(
        title,
        "Every selected task changes. You can undo it with ⌘Z.",
        c,
    );
    alert.setShowsSuppressionButton(true);
    let agreed = ask(&alert, "Change");
    let silenced = alert
        .suppressionButton()
        .is_some_and(|b| b.state() == NSControlStateValueOn);
    if agreed && silenced {
        defaults.setBool_forKey(true, &key);
    }
    agreed
}

/// Operator and value of a column filter, or `None` when cancelled.
pub fn filter_rule(column: Column, draft: Option<&Rule>, c: &Controller) -> Option<Rule> {
    let alert = alert(&format!("Filter by {}", column.title()), "", c);
    let view = NSView::initWithFrame(NSView::alloc(c.mtm()), rect(360.0, 24.0));
    let operators = column.operators();
    let popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(c.mtm()),
        rect(130.0, 24.0),
        false,
    );
    for operator in operators {
        popup.addItemWithTitle(&NSString::from_str(operator.title()));
    }
    let field = input(column.hint(), rect(220.0, 24.0), c);
    field.setFrameOrigin(NSPoint::new(140.0, 0.0));
    if let Some(rule) = draft {
        let index = operators.iter().position(|&o| o == rule.operator);
        popup.selectItemAtIndex(index.unwrap_or(0) as isize);
        field.setStringValue(&NSString::from_str(&rule.value));
    }
    view.addSubview(&popup);
    view.addSubview(&field);
    alert.setAccessoryView(Some(&view));
    alert.window().setInitialFirstResponder(Some(&field));
    if !ask(&alert, "Filter") {
        return None;
    }
    let index = popup.indexOfSelectedItem().max(0) as usize;
    let operator = operators.get(index).copied().unwrap_or(Operator::Contains);
    Some(Rule::new(
        column,
        operator,
        &field.stringValue().to_string(),
    ))
}
