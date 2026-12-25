//! Table of tasks with single-key shortcuts, active only while it has the focus.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSTableView};
use objc2_foundation::NSRect;
use std::cell::Cell;

const ESCAPE: u16 = 53;

pub struct Keys {
    /// What Return does.
    enter: Sel,
    /// The click in progress began in this table.
    pressed: Cell<bool>,
}

define_class!(
    // SAFETY: overrides event handling and forwards what it does not use; no Drop.
    #[unsafe(super(NSTableView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Keys]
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
            let action = key.filter(|_| !modified).and_then(|k| match k.as_str() {
                "\r" | "\u{3}" => Some(self.ivars().enter),
                other => shortcut(other),
            });
            if !modified && event.keyCode() == ESCAPE {
                return unsafe { self.deselectAll(None) };
            }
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

        /// A click on the overview can bring this table under the pointer. The
        /// second half of a double-click was not meant for it.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if event.clickCount() < 2 {
                self.ivars().pressed.set(true);
            }
            if self.ivars().pressed.get() {
                unsafe { msg_send![super(self), mouseDown: event] }
            }
        }

        #[unsafe(method(viewDidHide))]
        fn did_hide(&self) {
            self.ivars().pressed.set(false);
            unsafe { msg_send![super(self), viewDidHide] }
        }
    }
);

/// The letters follow common issue trackers.
fn shortcut(key: &str) -> Option<Sel> {
    match key {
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
    pub fn new(frame: NSRect, enter: Sel, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Keys {
            enter,
            pressed: Cell::new(false),
        });
        // SAFETY: the designated initialiser of NSTableView.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}
