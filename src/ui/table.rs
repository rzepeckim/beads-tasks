//! Task table with single-key shortcuts, active only while it has the focus.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSTableView};
use objc2_foundation::NSRect;

define_class!(
    // SAFETY: overrides only key handling and forwards unknown keys; no Drop.
    #[unsafe(super(NSTableView))]
    #[thread_kind = MainThreadOnly]
    pub struct TaskTable;

    impl TaskTable {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let modified = event.modifierFlags().intersects(
                NSEventModifierFlags::Command
                    | NSEventModifierFlags::Control
                    | NSEventModifierFlags::Option,
            );
            let key = event.charactersIgnoringModifiers().map(|s| s.to_string());
            let action = key.filter(|_| !modified).and_then(|k| shortcut(&k));
            match action {
                // No target: the responder chain ends at the controller.
                Some(action) => unsafe {
                    NSApplication::sharedApplication(self.mtm()).sendAction_to_from(
                        action,
                        None,
                        Some(self),
                    );
                },
                None => unsafe { msg_send![super(self), keyDown: event] },
            }
        }
    }
);

/// Return renames as in Finder; the letters follow common issue trackers.
fn shortcut(key: &str) -> Option<Sel> {
    match key {
        "\r" | "\u{3}" => Some(sel!(renameTask:)),
        "e" => Some(sel!(editDescription:)),
        "c" => Some(sel!(newTask:)),
        "s" => Some(sel!(chooseStatus:)),
        "p" => Some(sel!(choosePriority:)),
        "f" => Some(sel!(addFilter:)),
        "\u{7f}" => Some(sel!(deleteTasks:)),
        _ => None,
    }
}

impl TaskTable {
    pub fn new(frame: NSRect, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: the designated initialiser of NSTableView.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}
