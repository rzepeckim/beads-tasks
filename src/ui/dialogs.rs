//! Modal questions, all `NSAlert` with a symbol that shows what they are about.

use super::{Controller, choices, widgets};
use crate::time;
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{
    NSArray, NSCalendar, NSDate, NSPoint, NSRect, NSSize, NSString, NSUserDefaults, ns_string,
};

const TRASH: &str = "trash.circle.fill";

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
}

/// The symbol replaces the application icon and the yellow warning triangle.
fn alert(symbol: &str, title: &str, detail: &str, c: &Controller) -> Retained<NSAlert> {
    let alert = NSAlert::new(c.mtm());
    let color = if symbol == TRASH {
        NSColor::systemRedColor()
    } else {
        NSColor::systemBlueColor()
    };
    // A white sign on a coloured disc.
    let look = NSImageSymbolConfiguration::configurationWithPaletteColors(&NSArray::from_slice(&[
        &*NSColor::whiteColor(),
        &*color,
    ]));
    let look = look.configurationByApplyingConfiguration(
        &NSImageSymbolConfiguration::configurationWithPointSize_weight(48.0, unsafe {
            NSFontWeightRegular
        }),
    );
    let icon = widgets::symbol(symbol).and_then(|i| i.imageWithSymbolConfiguration(&look));
    unsafe { alert.setIcon(icon.as_deref()) };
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
    alert("exclamationmark.circle.fill", title, detail, c).runModal();
}

pub fn confirm(symbol: &str, title: &str, detail: &str, verb: &str, c: &Controller) -> bool {
    ask(&alert(symbol, title, detail, c), verb)
}

/// Like `confirm`, for what cannot be undone: the button is red.
pub fn confirm_delete(title: &str, detail: &str, c: &Controller) -> bool {
    let alert = alert(TRASH, title, detail, c);
    let delete = alert.addButtonWithTitle(ns_string!("Delete"));
    alert.addButtonWithTitle(ns_string!("Cancel"));
    delete.setHasDestructiveAction(true);
    // The default button of an active window is drawn in the accent colour, so
    // Return must not belong to this one. That also stops a stray Return from
    // deleting. The alert hands out the keys during layout.
    alert.layout();
    delete.setKeyEquivalent(ns_string!(""));
    alert.runModal() == NSAlertFirstButtonReturn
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
    let alert = alert("checkmark.circle.fill", &title, detail, c);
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
    let alert = alert("calendar.circle.fill", "Pick a date", "", c);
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
    let key = NSString::from_str(super::settings::SKIP_BULK_KEY);
    if defaults.boolForKey(&key) {
        return true;
    }
    let alert = alert(
        "list.bullet.circle.fill",
        title,
        "You can undo this with ⌘Z.",
        c,
    );
    alert.setShowsSuppressionButton(true);
    let agreed = ask(&alert, "Change");
    let silenced = alert
        .suppressionButton()
        .is_some_and(|b| b.state() == NSControlStateValueOn);
    if agreed && silenced {
        defaults.setBool_forKey(true, &key);
        // The settings window may be open and shows this choice too.
        c.sync_settings();
    }
    agreed
}
