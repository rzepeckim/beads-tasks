//! Figures above the task list: one segmented bar and a chip per state.

use super::{Controller, widgets};
use crate::model::Figures;
use crate::time;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBezierPath, NSColor, NSStackView, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::cell::RefCell;

const HEIGHT: f64 = 8.0;

#[derive(Default)]
pub struct Parts(RefCell<Vec<(f64, Retained<NSColor>)>>);

define_class!(
    // SAFETY: only overrides drawing and sizing of NSView; no Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Parts]
    pub struct Bar;

    impl Bar {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let size = self.bounds().size;
            let area = NSRect::new(NSPoint::new(0.0, 0.0), size);
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(area, 4.0, 4.0).addClip();
            NSColor::quaternaryLabelColor().setFill();
            NSBezierPath::fillRect(area);
            let parts = self.ivars().0.borrow();
            let total: f64 = parts.iter().map(|p| p.0).sum();
            let mut x = 0.0;
            for (count, color) in parts.iter().filter(|p| p.0 > 0.0) {
                let width = (size.width * count / total).max(2.0);
                color.setFill();
                // A hairline gap keeps neighbouring states apart.
                let part = NSSize::new((width - 1.5).max(1.0), size.height);
                NSBezierPath::fillRect(NSRect::new(NSPoint::new(x, 0.0), part));
                x += width;
            }
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic(&self) -> NSSize {
            NSSize::new(-1.0, HEIGHT)
        }
    }
);

impl Bar {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Parts::default());
        // SAFETY: plain NSView init.
        unsafe { msg_send![super(this), init] }
    }
}

/// Redraws the bar and the chips; a chip switches the list to its state.
pub fn show(bar: &Bar, chips: &NSStackView, figures: &Figures, c: &Controller) {
    let done = NSColor::systemGreenColor();
    let active = NSColor::systemBlueColor();
    let blocked = NSColor::systemOrangeColor();
    let to_do = NSColor::systemGrayColor();
    let deferred = NSColor::tertiaryLabelColor();
    *bar.ivars().0.borrow_mut() = vec![
        (figures.done as f64, done.clone()),
        (figures.in_progress as f64, active.clone()),
        (figures.blocked as f64, blocked.clone()),
        (figures.to_do as f64, to_do.clone()),
        (figures.deferred as f64, deferred.clone()),
    ];
    bar.setNeedsDisplay(true);

    for view in chips.arrangedSubviews().iter() {
        view.removeFromSuperview();
    }
    let running = match figures.longest {
        Some(age) if figures.in_progress > 0 => format!(
            "{} in progress · {}",
            figures.in_progress,
            time::duration(age)
        ),
        _ => format!("{} in progress", figures.in_progress),
    };
    let mut list = vec![
        (
            "checkmark.circle.fill",
            &done,
            format!("{} done", figures.done),
            "filter=done",
        ),
        ("circle.lefthalf.filled", &active, running, "filter=queue"),
        (
            "circle",
            &to_do,
            format!("{} to do", figures.to_do),
            "filter=queue",
        ),
        (
            "lock.fill",
            &blocked,
            format!("{} blocked", figures.blocked),
            "filter=blocked",
        ),
        (
            "moon.zzz",
            &deferred,
            format!("{} deferred", figures.deferred),
            "filter=deferred",
        ),
    ];
    if figures.sprints > 0 {
        let sprints = format!("{}/{} sprints", figures.sprints_done, figures.sprints);
        list.push(("flag.fill", &to_do, sprints, ""));
    }
    for (icon, color, title, command) in list {
        let chip = widgets::link(&title, None, command, c);
        if let Some(image) = widgets::tinted(icon, color) {
            chip.setImage(Some(&image));
            chip.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageLeading);
        }
        chips.addArrangedSubview(&chip);
    }
}
