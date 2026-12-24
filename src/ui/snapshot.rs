//! Development aid: `BEADS_SNAPSHOT=out.png cargo run -- <project>` renders the
//! window to a file without needing the screen recording permission.

use super::Controller;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSBitmapImageFileType};
use objc2_foundation::{NSDictionary, NSIndexSet, NSString, NSTimer};

pub fn schedule(controller: &Controller) {
    if std::env::var_os("BEADS_SNAPSHOT").is_some() {
        unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                8.0,
                controller,
                sel!(writeSnapshot:),
                None,
                false,
            )
        };
    }
}

pub fn write(controller: &Controller) {
    let Ok(path) = std::env::var("BEADS_SNAPSHOT") else {
        return;
    };
    let ui = controller.ui();
    // A row below the first section, so the highlighted one stays unselected.
    let row = if ui.table.numberOfRows() > 3 { 3 } else { 1 };
    if ui.table.numberOfRows() > row as isize {
        ui.table
            .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
    }
    if std::env::var_os("BEADS_SNAPSHOT_MULTI").is_some() {
        ui.table
            .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row + 1), true);
    }
    if std::env::var_os("BEADS_SNAPSHOT_SETTINGS").is_some() {
        controller.show_settings();
    }
    let window = match controller.ivars().preferences.get() {
        Some(preferences) => &preferences.window,
        None => &ui.window,
    };
    window.displayIfNeeded();
    // The superview of the content view includes the title bar and toolbar.
    let view = window
        .contentView()
        .and_then(|v| unsafe { v.superview() })
        .expect("window frame view");
    let bounds = view.bounds();
    let image = view
        .bitmapImageRepForCachingDisplayInRect(bounds)
        .expect("bitmap");
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &image);
    let data = unsafe {
        image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .expect("png");
    data.writeToFile_atomically(&NSString::from_str(&path), true);
    NSApplication::sharedApplication(controller.mtm()).terminate(None);
}
