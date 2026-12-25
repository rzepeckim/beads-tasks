//! Development aid: renders the window to a file without needing the screen
//! recording permission. `scripts/screenshots.sh` drives it.
//!
//! - `BEADS_SNAPSHOT=out.png` writes the window, then quits. An open sheet goes
//!   to `out.sheet.png`.
//! - `BEADS_SNAPSHOT_SELECT=id` selects a task.
//! - `BEADS_SNAPSHOT_SHOW=a,b` with `multi`, `settings`, `activity`, `guide`,
//!   `overview` (the other pictures show the first project), `walk` (checks it), `task`, `sprint`, `more`, `filter`, `sprintview`, `inspector` (the details
//!   panel is closed otherwise), `palette`. The palette and sheets are written
//!   next to the window.
//! - `BEADS_SNAPSHOT_QUERY=text` types into the palette.
//! - `BEADS_SNAPSHOT_STEP=n` opens the tour at a step, or a settings pane;
//!   `try` runs the demo of the step, `check` clicks through the settings,
//!   `menus` lists the menu bar, `commands` runs every entry of the palette.
//! - `BEADS_SNAPSHOT_WAIT=seconds` waits longer before writing, to catch a refresh.
//! - `BEADS_APPEARANCE=light|dark` overrides the system appearance.

use super::Controller;
use crate::filter::{Column, Operator, Rule};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{
    NSDictionary, NSIndexSet, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer,
    ns_string,
};

use std::cell::Cell;

/// Pixels per point in the written picture.
const SCALE: f64 = 3.0;

/// Pictures are taken while somebody works on this Mac: the app stays in the
/// background and its windows are invisible, yet they draw as if active.
/// Returns whether that is wanted.
pub fn stay_out_of_the_way() -> bool {
    if std::env::var_os("BEADS_SNAPSHOT").is_none() {
        return false;
    }
    extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
        Bool::YES
    }
    extern "C-unwind" fn see_through(window: &NSWindow, _: Sel, _: f64) {
        // SAFETY: the original implementation, kept under another name.
        unsafe {
            ORIGINAL_ALPHA
                .with(|o| (o.get().expect("set below"))(window, sel!(setAlphaValue:), 0.0))
        }
    }
    extern "C-unwind" fn order(window: &NSWindow, name: Sel, place: isize, other: isize) {
        window.setAlphaValue(0.0);
        window.setIgnoresMouseEvents(true);
        // SAFETY: as above.
        unsafe {
            ORIGINAL_ORDER.with(|o| (o.get().expect("set below"))(window, name, place, other))
        }
    }
    let replace = |class: &AnyClass, name: Sel, new: Imp| {
        class
            .instance_method(name)
            // SAFETY: every replacement has the signature of its method.
            .map(|method| unsafe { method.set_implementation(new) })
    };
    // SAFETY: function pointers of the signatures AppKit declares.
    unsafe {
        let window = NSWindow::class();
        let yes: Imp = std::mem::transmute(yes as extern "C-unwind" fn(_, _) -> _);
        for name in [
            c"_hasActiveAppearance",
            c"_hasKeyAppearance",
            c"hasKeyAppearance",
        ] {
            replace(window, Sel::register(name), yes);
        }
        replace(NSApplication::class(), sel!(isActive), yes);
        let new: Imp = std::mem::transmute(see_through as extern "C-unwind" fn(_, _, _));
        let old = replace(window, sel!(setAlphaValue:), new).expect("a method of NSWindow");
        ORIGINAL_ALPHA.set(Some(std::mem::transmute::<Imp, Alpha>(old)));
        let new: Imp = std::mem::transmute(order as extern "C-unwind" fn(_, _, _, _));
        let old =
            replace(window, sel!(orderWindow:relativeTo:), new).expect("a method of NSWindow");
        ORIGINAL_ORDER.set(Some(std::mem::transmute::<Imp, Order>(old)));
    }
    true
}

type Alpha = unsafe extern "C-unwind" fn(&NSWindow, Sel, f64);
type Order = unsafe extern "C-unwind" fn(&NSWindow, Sel, isize, isize);

thread_local! {
    static ORIGINAL_ALPHA: Cell<Option<Alpha>> = const { Cell::new(None) };
    static ORIGINAL_ORDER: Cell<Option<Order>> = const { Cell::new(None) };
}

pub fn schedule(controller: &Controller) {
    if std::env::var_os("BEADS_SNAPSHOT").is_none() {
        return;
    }
    if let Ok(appearance) = std::env::var("BEADS_APPEARANCE") {
        let name = unsafe {
            if appearance == "light" {
                NSAppearanceNameAqua
            } else {
                NSAppearanceNameDarkAqua
            }
        };
        NSApplication::sharedApplication(controller.mtm())
            .setAppearance(NSAppearance::appearanceNamed(name).as_deref());
    }
    // Loading takes a moment; the second timer lets the changes settle.
    let wait = std::env::var("BEADS_SNAPSHOT_WAIT").ok();
    let wait = wait.and_then(|s| s.parse().ok()).unwrap_or(1.5);
    for delay in [3.0, 3.0 + wait] {
        unsafe {
            let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                delay,
                controller,
                sel!(writeSnapshot:),
                None,
                false,
            );
            // The common modes keep it running while a question is open.
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        }
    }
}

pub fn write(controller: &Controller) {
    let Ok(path) = std::env::var("BEADS_SNAPSHOT") else {
        return;
    };
    let show = std::env::var("BEADS_SNAPSHOT_SHOW").unwrap_or_default();
    let has = |what: &str| show.split(',').any(|s| s == what);
    if !controller.ivars().staged.replace(true) {
        stage(controller, &has);
        return;
    }
    let main = &controller.ui().window;
    let window = match (
        controller.ivars().preferences.get(),
        controller.ivars().activity.get(),
    ) {
        (Some(preferences), _) if has("settings") => &*preferences.window,
        (_, Some(activity)) if has("activity") => activity.window(),
        _ => &**main,
    };
    render(window, &path);
    if let Some(bubble) = controller.guide_window() {
        render(&bubble, &path.replace(".png", ".sheet.png"));
        // Where the bubble landed, to check it points at the right control.
        eprintln!("window {:?} bubble {:?}", window.frame(), bubble.frame());
    }
    if let Some(sheet) = main.attachedSheet() {
        render(&sheet, &path.replace(".png", ".sheet.png"));
    }
    if let Some(question) = NSApplication::sharedApplication(controller.mtm()).modalWindow() {
        eprintln!("question is key: {}", question.isKeyWindow());
        render(&question, &path.replace(".png", ".sheet.png"));
    }
    if has("palette") {
        render(
            controller.palette().window(),
            &path.replace(".png", ".sheet.png"),
        );
    }
    NSApplication::sharedApplication(controller.mtm()).terminate(None);
}

fn stage(controller: &Controller, has: &dyn Fn(&str) -> bool) {
    if has("walk") {
        check_overview(controller);
    }
    if !has("overview") {
        controller.browse(None);
    }
    // The details panel only appears in the shots that are about it.
    let split = controller
        .ui()
        .window
        .contentViewController()
        .and_then(|c| c.downcast::<NSSplitViewController>().ok());
    if let Some(details) = split.and_then(|s| s.splitViewItems().iter().nth(2)) {
        if has("reveal") {
            check_reveal(controller, &details);
        }
        // From here on it stays as the picture needs it.
        let mut settings = controller.settings();
        settings.details = super::settings::DETAILS_MANUAL;
        controller.ivars().settings.set(Some(settings));
        details.setCollapsed(!has("inspector"));
    }
    // The selection material of the sidebar renders as solid black in a light
    // picture, hiding the project name.
    if std::env::var("BEADS_APPEARANCE").is_ok_and(|a| a == "light") {
        unsafe { controller.ui().outline.deselectAll(None) };
    }
    if has("sprintview") {
        let newest = controller
            .ivars()
            .state
            .borrow()
            .snapshot()
            .and_then(|s| s.sprints().into_iter().find(|s| s.done < s.total))
            .map(|s| s.label);
        controller.browse(newest);
    }
    if has("filter") {
        controller.add_rule(Rule::new(Column::Priority, Operator::AtMost, "1"));
        controller.add_rule(Rule::new(
            Column::Title,
            Operator::Regex,
            "(sync|offline|push)",
        ));
    }
    if let Ok(id) = std::env::var("BEADS_SNAPSHOT_SELECT") {
        if has("overview") {
            controller.pick_in_overview(&id);
        } else {
            controller.open_issue(&id);
        }
    }
    if has("commands") {
        let id = std::env::var("BEADS_SNAPSHOT_SELECT").unwrap_or_default();
        controller.check_commands(&id);
    }
    let table = &controller.ui().table;
    if has("multi") && table.selectedRow() >= 0 {
        for next in 1..3 {
            let row = NSIndexSet::indexSetWithIndex(table.selectedRow() as usize + next);
            table.selectRowIndexes_byExtendingSelection(&row, true);
        }
    }
    if has("palette") {
        if has("find") {
            controller.narrow("offline");
            controller.find();
        } else {
            controller.show_palette();
        }
        if let Ok(query) = std::env::var("BEADS_SNAPSHOT_QUERY") {
            controller.palette().type_text(&query);
        }
        if has("hover") {
            check_palette(controller);
        }
    }
    if has("settings") {
        controller.show_settings();
        if let Some(preferences) = controller.ivars().preferences.get() {
            let pane = std::env::var("BEADS_SNAPSHOT_STEP").ok();
            let pane = pane.and_then(|s| s.parse().ok()).unwrap_or(0);
            preferences.tabs.setSelectedTabViewItemIndex(pane);
            if has("check") {
                check_settings(controller, &preferences.tabs);
            }
        }
    }
    if has("menus") {
        print_menus(controller);
    }
    if has("activity") {
        controller.show_activity();
    }
    if has("guide") {
        controller.show_guide();
        if let Some(step) = std::env::var("BEADS_SNAPSHOT_STEP")
            .ok()
            .and_then(|s| s.parse().ok())
        {
            controller.guide_page(step);
        }
        if has("try") {
            controller.guide_try();
        }
    }
    if has("task") {
        controller.compose("task");
    }
    if has("sprint") {
        controller.compose("sprint");
    }
    if has("more") {
        controller.form_more();
    }
    // Last, because a question blocks until it is answered.
    if let Ok(id) = std::env::var("BEADS_SNAPSHOT_SELECT") {
        if has("delete") {
            controller.delete(&[id]);
        } else if has("done") {
            controller.set_status(&[id], "closed");
        }
    }
    // Checks that the sheet can be left: no sheet file means it closed.
    if let Some(sheet) = controller.ui().window.attachedSheet() {
        for (flag, key, code, modifiers) in [
            ("escape", "\u{1b}", 53, NSEventModifierFlags::empty()),
            ("command-w", "w", 13, NSEventModifierFlags::Command),
        ] {
            if has(flag) {
                press(&sheet, key, code, modifiers);
            }
        }
        if has("cancel")
            && let Some(button) = sheet.contentView().and_then(|v| find_button(&v, "Cancel"))
        {
            unsafe { button.performClick(None) };
        }
    }
}

/// The way from the overview into a project and back.
fn check_overview(controller: &Controller) {
    let report = |what: &str, ok: bool| eprintln!("{}: {what}", if ok { "ok" } else { "FAIL" });
    let picked = || controller.ivars().state.borrow().picked.clone();
    let project = || controller.ivars().state.borrow().project;
    let table = controller.ui().overview.table();
    report("the app starts on the overview", controller.on_overview());
    controller.pick_in_overview("api-b1");
    report(
        "a selected task makes its project the current one",
        project() == 1 && picked() == ["api-b1"] && controller.on_overview(),
    );
    controller.show_issues();
    report("a refresh keeps the selection", table.selectedRow() == 1);
    // Another task starts, on screen only: the list gets longer above the view.
    table.scrollRowToVisible(table.numberOfRows() - 1);
    let top = || table.visibleRect().origin.y;
    let before = top();
    {
        let mut state = controller.ivars().state.borrow_mut();
        if let Some(snapshot) = state.projects[2].snapshot.as_mut() {
            snapshot.edit("web-a2", |issue| {
                issue.status = "in_progress".into();
                issue.started_at = crate::time::format(crate::time::now());
            });
        }
    }
    controller.show_issues();
    report(
        "a new line keeps selection and scroll position",
        table.selectedRow() == 2 && before > 0.0 && (top() - before).abs() < 1.0,
    );
    controller.focus_table();
    press_in(table, "\r", 36);
    report(
        "return opens the task in its project",
        !controller.on_overview() && picked() == ["api-b1"] && project() == 1,
    );
    report("the list has the focus", {
        let list: &NSResponder = &controller.ui().table;
        controller
            .ui()
            .window
            .firstResponder()
            .is_some_and(|r| std::ptr::eq(&*r, list))
    });
    controller.go(false);
    report(
        "back returns to the overview",
        controller.on_overview() && picked().is_empty(),
    );
    controller.go(true);
    report("forward goes to the task again", picked() == ["api-b1"]);
    controller.show_overview();
    controller.browse(None);
    controller.go(false);
    report("back leaves an opened project", controller.on_overview());
    controller.show_overview();
}

fn press_in(view: &NSView, key: &str, code: u16) {
    let key = NSString::from_str(key);
    let number = view.window().map_or(0, |w| w.windowNumber());
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::new(0.0, 0.0),
        NSEventModifierFlags::empty(),
        0.0,
        number,
        None,
        &key,
        &key,
        false,
        code,
    );
    if let Some(event) = event {
        view.keyDown(&event);
    }
}

/// The details panel comes and goes with the selection, but obeys the user.
fn check_reveal(controller: &Controller, details: &NSSplitViewItem) {
    let report = |what: &str, ok: bool| eprintln!("{}: {what}", if ok { "ok" } else { "FAIL" });
    let table = &controller.ui().table;
    let pick = |row| {
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
    };
    report("the panel starts closed", details.isCollapsed());
    pick(1);
    report("a selected task opens it", !details.isCollapsed());
    pick(2);
    report("it stays open for the next task", !details.isCollapsed());
    controller.focus_table();
    press_in(table, "\u{1b}", 53);
    report("escape clears the selection", table.selectedRow() < 0);
    report("it closes without a selection", details.isCollapsed());
    pick(1);
    controller.switch_pane(super::DETAILS);
    pick(2);
    report("closed by hand it stays closed", details.isCollapsed());
    controller.perform("edit=description", &controller.picked());
    report("editing a text opens it", !details.isCollapsed());
    controller.stop_editing();
    unsafe { table.deselectAll(None) };
    pick(1);
    controller.show_overview();
    report(
        "it closes on the way to the overview",
        details.isCollapsed(),
    );
    controller.browse(None);
}

/// Where the palette opens, how it fits and what the pointer does in it.
fn check_palette(controller: &Controller) {
    let report = |what: &str, ok: bool| eprintln!("{}: {what}", if ok { "ok" } else { "FAIL" });
    let palette = controller.palette();
    let (window, full) = (controller.ui().window.frame(), palette.window().frame());
    let middle = |r: NSRect| r.origin.x + r.size.width / 2.0;
    report(
        "the palette opens in the middle",
        (middle(window) - middle(full)).abs() <= 1.0,
    );
    palette.type_text("Offline sync for sub");
    let few = palette.window().frame();
    let top = |r: NSRect| r.origin.y + r.size.height;
    report(
        "it shrinks to a few results and stays in place",
        few.size.height < full.size.height && top(few) == top(full),
    );
    palette.type_text("");
    palette.hover(3);
    report("the pointer selects an entry", palette.row() == 3);
    palette.hover(0);
    report("a heading is passed over", palette.row() == 3);
}

/// Clicks through the settings and reports whether the main window followed.
fn check_settings(controller: &Controller, tabs: &NSTabViewController) {
    let panes: Vec<_> = tabs
        .tabViewItems()
        .iter()
        .filter_map(|item| item.viewController(controller.mtm()))
        .map(|pane| pane.view())
        .collect();
    let click = |title: &str| match panes.iter().find_map(|v| find_button(v, title)) {
        Some(button) => unsafe { button.performClick(None) },
        None => eprintln!("FAIL: no button {title}"),
    };
    let report = |what: &str, ok: bool| {
        eprintln!("{}: {what}", if ok { "ok" } else { "FAIL" });
    };
    let table = &controller.ui().table;
    let sprint = table.tableColumnWithIdentifier(ns_string!("sprint"));
    let sprint = sprint.expect("sprint column");
    let badge = || {
        NSApplication::sharedApplication(controller.mtm())
            .dockTile()
            .badgeLabel()
            .is_some()
    };
    report("the badge starts on", badge());
    click("Show the number of running tasks");
    report("the badge can be turned off", !badge());
    click("Sprint");
    report("a column hides", sprint.isHidden());
    click("Progress bar above the list");
    report("the progress bar hides", controller.ui().bar.isHidden());
    click("Ask before changing several tasks");
    report(
        "the bulk question is off",
        !controller.settings().confirm_bulk,
    );
    click("Restore Defaults");
    report(
        "defaults come back",
        badge()
            && !sprint.isHidden()
            && !controller.ui().bar.isHidden()
            && controller.settings().confirm_bulk,
    );
}

/// Lists the menus as the user would see them.
fn print_menus(controller: &Controller) {
    eprintln!("key window: {}", controller.ui().window.isKeyWindow());
    if let Some(bar) = NSApplication::sharedApplication(controller.mtm()).mainMenu() {
        for menu in bar.itemArray().iter().filter_map(|i| i.submenu()) {
            menu.update();
            let titles: Vec<String> = menu
                .itemArray()
                .iter()
                .filter(|i| !i.isHidden())
                .map(|i| format!("{}{}", i.title(), if i.isEnabled() { "" } else { " (off)" }))
                .collect();
            eprintln!("menu {}: {}", menu.title(), titles.join(" | "));
        }
    }
}

fn press(window: &NSWindow, key: &str, code: u16, modifiers: NSEventModifierFlags) {
    let key = NSString::from_str(key);
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::new(0.0, 0.0),
        modifiers,
        0.0,
        window.windowNumber(),
        None,
        &key,
        &key,
        false,
        code,
    );
    if let Some(event) = event {
        window.performKeyEquivalent(&event);
    }
}

fn find_button(view: &NSView, title: &str) -> Option<objc2::rc::Retained<NSButton>> {
    view.subviews()
        .iter()
        .find_map(|child| match child.clone().downcast::<NSButton>() {
            Ok(button) if button.title().to_string() == title => Some(button),
            _ => find_button(&child, title),
        })
}

fn render(window: &NSWindow, path: &str) {
    window.displayIfNeeded();
    // The superview of the content view includes the title bar and toolbar.
    let view = window
        .contentView()
        .and_then(|v| unsafe { v.superview() })
        .expect("window frame view");
    let bounds = view.bounds();
    // Three pixels per point, so the pictures stay sharp when a page enlarges them.
    let Some(image) = (unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            (bounds.size.width * SCALE) as isize,
            (bounds.size.height * SCALE) as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }) else {
        return;
    };
    image.setSize(bounds.size);
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &image);
    let data = unsafe {
        image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    };
    if let Some(data) = data {
        data.writeToFile_atomically(&NSString::from_str(path), true);
    } else {
        eprintln!("{}", ns_string!("could not encode the snapshot"));
    }
}
