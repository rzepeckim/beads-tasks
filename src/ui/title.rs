//! The editable title of a task, as tall as its text needs.

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString};
use std::cell::Cell;

define_class!(
    // SAFETY: only overrides sizing and the typing hook of NSTextField; no Drop.
    #[unsafe(super(NSTextField))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<f64>]
    pub struct TitleField;

    impl TitleField {
        // An editable field reports the height of one line, however long the
        // text is, so the height is measured for the width it was given.
        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_size(&self) -> NSSize {
            let width = self.ivars().get();
            let height = match self.cell() {
                Some(cell) if width > 0.0 => {
                    // Reading the value takes over what is being typed.
                    let _ = self.stringValue();
                    let room = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, 10_000.0));
                    cell.cellSizeForBounds(room).height
                }
                _ => 20.0,
            };
            NSSize::new(unsafe { NSViewNoIntrinsicMetric }, height.ceil())
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            if self.ivars().replace(size.width) != size.width {
                self.invalidateIntrinsicContentSize();
            }
        }

        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, notification: &NSNotification) {
            let _: () = unsafe { msg_send![super(self), textDidChange: notification] };
            self.invalidateIntrinsicContentSize();
        }
    }
);

impl TitleField {
    pub fn new(text: &str, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Cell::new(0.0));
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setStringValue(&NSString::from_str(text));
        this.setFont(Some(&NSFont::boldSystemFontOfSize(17.0)));
        this.setBordered(false);
        this.setBezeled(false);
        this.setDrawsBackground(false);
        this.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        this.setMaximumNumberOfLines(0);
        if let Some(cell) = this.cell() {
            cell.setScrollable(false);
            cell.setWraps(true);
        }
        this
    }
}
