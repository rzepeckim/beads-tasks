//! Table row for a task that is being worked on: tinted, with an accent bar.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBezierPath, NSColor, NSTableRowView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

define_class!(
    // SAFETY: overrides only drawing, as NSTableRowView expects; no Drop.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    pub struct ActiveRow;

    impl ActiveRow {
        #[unsafe(method(drawBackgroundInRect:))]
        fn draw_background(&self, dirty: NSRect) {
            let _: () = unsafe { msg_send![super(self), drawBackgroundInRect: dirty] };
            let bounds = self.bounds();
            let blue = NSColor::systemBlueColor();
            let area = NSRect::new(
                NSPoint::new(10.0, 1.0),
                NSSize::new(bounds.size.width - 20.0, bounds.size.height - 2.0),
            );
            blue.colorWithAlphaComponent(0.22).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(area, 5.0, 5.0).fill();
            blue.setFill();
            let bar = NSRect::new(NSPoint::new(11.0, 4.0), NSSize::new(3.0, bounds.size.height - 8.0));
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bar, 1.5, 1.5).fill();
        }
    }
);

impl ActiveRow {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: plain NSView init.
        unsafe { msg_send![super(this), init] }
    }
}
