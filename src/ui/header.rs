//! Above the task list: a tile per filter and a segmented progress bar.
//! Both switch the list to the state that is clicked.

use super::{Controller, tips, widgets};
use crate::model::{Figures, Filter};
use crate::time;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSButton, NSColor, NSControl, NSCursor, NSEvent, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSImage, NSStackView, NSStringDrawing,
    NSTrackingArea, NSTrackingAreaOptions, NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString, ns_string};
use std::cell::{Cell, OnceCell, RefCell};

/// Height of the bar's click target and of the line drawn in it.
const TARGET: f64 = 16.0;
const LINE: f64 = 8.0;
const TILE: f64 = 52.0;
/// The states that always have a tile.
const TILES: [Filter; 4] = [
    Filter::Queue,
    Filter::InProgress,
    Filter::Blocked,
    Filter::Done,
];

/// The states of the bar in the order of the tiles. "To do" is what the queue
/// tile adds to running work.
const PARTS: [Filter; 5] = [
    Filter::ToDo,
    Filter::InProgress,
    Filter::Blocked,
    Filter::Deferred,
    Filter::Done,
];

/// How much the other states fade while the pointer is on one of them.
const FADED: f64 = 0.35;

#[derive(Default)]
pub struct Parts {
    counts: RefCell<Vec<(Filter, usize)>>,
    /// The state under the pointer.
    hover: Cell<Option<Filter>>,
    /// AppKit does not retain the texts of tool tip areas.
    tips: RefCell<Vec<Retained<NSString>>>,
}

fn color(filter: Filter) -> Retained<NSColor> {
    match filter {
        Filter::InProgress => NSColor::systemBlueColor(),
        Filter::Blocked => NSColor::systemOrangeColor(),
        Filter::Done => NSColor::systemGreenColor(),
        Filter::Deferred => NSColor::systemPurpleColor(),
        Filter::Queue | Filter::ToDo | Filter::All => NSColor::systemGrayColor(),
    }
}

impl Parts {
    /// State, start and width of every non-empty part across `full` points.
    fn spans(&self, full: f64) -> Vec<(Filter, f64, f64)> {
        let counts = self.counts.borrow();
        let total: usize = counts.iter().map(|p| p.1).sum();
        let mut x = 0.0;
        counts
            .iter()
            .filter(|p| p.1 > 0)
            .map(|&(filter, count)| {
                let width = (full * count as f64 / total as f64).max(2.0);
                x += width;
                (filter, x - width, width)
            })
            .collect()
    }
}

define_class!(
    // SAFETY: overrides drawing, sizing, cursor and clicks of NSControl; no Drop.
    #[unsafe(super(NSControl))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Parts]
    pub struct Bar;

    impl Bar {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let width = self.bounds().size.width;
            let y = (self.bounds().size.height - LINE) / 2.0;
            let area = NSRect::new(NSPoint::new(0.0, y), NSSize::new(width, LINE));
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(area, 4.0, 4.0).addClip();
            NSColor::quaternaryLabelColor().setFill();
            NSBezierPath::fillRect(area);
            let hover = self.ivars().hover.get();
            for (filter, x, part) in self.ivars().spans(width) {
                let faded = hover.is_some_and(|h| h != filter);
                let alpha = if faded { FADED } else { 1.0 };
                color(filter).colorWithAlphaComponent(alpha).setFill();
                // A hairline gap keeps neighbouring states apart.
                let size = NSSize::new((part - 1.5).max(1.0), LINE);
                NSBezierPath::fillRect(NSRect::new(NSPoint::new(x, y), size));
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let Some(filter) = self.state_at(event) else {
                return;
            };
            let command = format!("filter={}", filter.title().to_lowercase());
            self.setIdentifier(Some(&NSString::from_str(&command)));
            // SAFETY: action and target are the ones set on this control.
            unsafe { self.sendAction_to(self.action(), self.target().as_deref()) };
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.set_hover(self.state_at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _: &NSEvent) {
            self.set_hover(None);
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: forwards to the implementation of NSView.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.place_tips();
        }

        #[unsafe(method(resetCursorRects))]
        fn cursor_rects(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::pointingHandCursor());
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic(&self) -> NSSize {
            NSSize::new(-1.0, TARGET)
        }
    }
);

impl Bar {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Parts::default());
        // SAFETY: plain NSView init.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        // SAFETY: the view owns the area and outlives it.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                this.bounds(),
                NSTrackingAreaOptions::MouseMoved
                    | NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveInKeyWindow
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&area);
        this
    }

    fn state_at(&self, event: &NSEvent) -> Option<Filter> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None).x;
        self.ivars()
            .spans(self.bounds().size.width)
            .into_iter()
            .find(|(_, x, width)| at >= *x && at < x + width)
            .map(|(filter, ..)| filter)
    }

    fn set_hover(&self, filter: Option<Filter>) {
        if self.ivars().hover.replace(filter) != filter {
            NSView::setNeedsDisplay(self, true);
        }
    }

    /// Every colour explains itself.
    fn place_tips(&self) {
        self.removeAllToolTips();
        let bounds = self.bounds().size;
        let counts = self.ivars().counts.borrow();
        let mut texts = Vec::new();
        for (filter, x, width) in self.ivars().spans(bounds.width) {
            let count = counts.iter().find(|p| p.0 == filter).map_or(0, |p| p.1);
            let text = NSString::from_str(&tips::part(filter, count));
            let area = NSRect::new(NSPoint::new(x, 0.0), NSSize::new(width, bounds.height));
            // SAFETY: the text is kept in `tips` until the areas are removed.
            unsafe { self.addToolTipRect_owner_userData(area, &text, std::ptr::null_mut()) };
            texts.push(text);
        }
        *self.ivars().tips.borrow_mut() = texts;
    }
}

pub struct Face {
    icon: Option<Retained<NSImage>>,
    selected_icon: Option<Retained<NSImage>>,
    figure: Retained<NSString>,
    title: Retained<NSString>,
    selected: bool,
}

define_class!(
    // SAFETY: only overrides drawing and sizing of NSButton; no Drop.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = OnceCell<Face>]
    pub struct Tile;

    impl Tile {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let Some(face) = self.ivars().get() else {
                return;
            };
            let bounds = self.bounds();
            let (width, height) = (bounds.size.width, bounds.size.height);
            let fill = if face.selected {
                NSColor::controlAccentColor()
            } else if self.isHighlighted() {
                NSColor::tertiaryLabelColor()
            } else {
                NSColor::quaternaryLabelColor()
            };
            fill.setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, 10.0, 10.0).fill();
            let (ink, quiet) = if face.selected {
                let white = NSColor::alternateSelectedControlTextColor();
                (white.clone(), white)
            } else {
                (NSColor::labelColor(), NSColor::secondaryLabelColor())
            };
            // Buttons are flipped: y grows downwards.
            let icon = if face.selected { &face.selected_icon } else { &face.icon };
            if let Some(icon) = icon {
                let size = icon.size();
                icon.drawInRect(NSRect::new(NSPoint::new(9.0, 8.0), size));
            }
            let figure = attributes(&NSFont::monospacedDigitSystemFontOfSize_weight(18.0, 0.4), &ink);
            // SAFETY: the dictionary holds a font and a colour under their keys.
            unsafe {
                let size = face.figure.sizeWithAttributes(Some(&figure));
                let x = (width - size.width - 9.0).max(30.0);
                face.figure.drawAtPoint_withAttributes(NSPoint::new(x, 6.0), Some(&figure));
                let title = attributes(&NSFont::systemFontOfSize_weight(11.0, 0.23), &quiet);
                let line = NSRect::new(NSPoint::new(9.0, height - 20.0), NSSize::new(width - 14.0, 15.0));
                face.title.drawInRect_withAttributes(line, Some(&title));
            }
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic(&self) -> NSSize {
            NSSize::new(-1.0, TILE)
        }
    }
);

fn attributes(font: &NSFont, color: &NSColor) -> Retained<NSDictionary<NSString, AnyObject>> {
    let values: [&AnyObject; 2] = [font, color];
    // SAFETY: AppKit's attribute names are constant strings.
    let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    NSDictionary::from_slices(&keys, &values)
}

/// A clickable figure.
fn tile(
    icon: &str,
    color: &NSColor,
    figure: &str,
    title: &str,
    command: &str,
    selected: bool,
    c: &Controller,
) -> Retained<Tile> {
    let this = Tile::alloc(c.mtm()).set_ivars(OnceCell::new());
    // SAFETY: plain NSView init.
    let this: Retained<Tile> = unsafe { msg_send![super(this), init] };
    let _ = this.ivars().set(Face {
        icon: widgets::tinted(icon, color),
        selected_icon: widgets::tinted(icon, &NSColor::alternateSelectedControlTextColor()),
        figure: NSString::from_str(figure),
        title: NSString::from_str(title),
        selected,
    });
    this.setBordered(false);
    this.setTitle(ns_string!(""));
    let spoken = NSString::from_str(&format!("{title}: {figure}"));
    this.setAccessibilityLabel(Some(&spoken));
    this.setIdentifier(Some(&NSString::from_str(command)));
    // SAFETY: the controller outlives its views and answers `run:`.
    unsafe {
        this.setTarget(Some(c));
        this.setAction(Some(sel!(run:)));
    }
    widgets::shrinkable(&this);
    this
}

/// Gives the bar its parts.
pub fn fill(bar: &Bar, figures: &Figures) {
    let parts = PARTS.map(|part| {
        let count = match part {
            Filter::ToDo => figures.to_do,
            Filter::InProgress => figures.in_progress,
            Filter::Blocked => figures.blocked,
            Filter::Done => figures.done,
            _ => figures.deferred,
        };
        (part, count)
    });
    let spoken = parts.map(|(part, count)| format!("{count} {}", part.title().to_lowercase()));
    bar.setAccessibilityLabel(Some(&NSString::from_str(&spoken.join(", "))));
    *bar.ivars().counts.borrow_mut() = parts.to_vec();
    bar.place_tips();
    NSView::setNeedsDisplay(bar, true);
    if let Some(window) = bar.window() {
        window.invalidateCursorRectsForView(bar);
    }
}

/// Redraws the bar and the tiles for the task list shown with `filter`.
pub fn show(
    bar: &Bar,
    tiles: &NSStackView,
    figures: &Figures,
    counts: &[usize; Filter::ALL.len()],
    filter: Filter,
    c: &Controller,
) {
    fill(bar, figures);

    for view in tiles.arrangedSubviews().iter() {
        view.removeFromSuperview();
    }
    for (&of, count) in Filter::ALL.iter().zip(counts) {
        // The other states get a tile only while shown. Every colour of the bar
        // has one, so "Deferred" joins as soon as something is put off.
        let deferred = of == Filter::Deferred && *count > 0;
        if !TILES.contains(&of) && of != filter && !deferred {
            continue;
        }
        // The queue lists the next steps of a chain as well, still locked. They
        // count as blocked, so the tiles add up like the parts of the bar.
        let count = match of {
            Filter::Queue => figures.in_progress + figures.to_do,
            _ => *count,
        };
        let icon = match of {
            Filter::Queue => "tray.full",
            Filter::InProgress => "circle.lefthalf.filled",
            Filter::ToDo => "circle",
            Filter::Blocked => "lock.fill",
            Filter::Deferred => "moon.zzz.fill",
            Filter::Done => "checkmark.circle.fill",
            Filter::All => "square.stack",
        };
        // Clicking the tile that is already on widens the list to everything.
        let next = match of {
            Filter::All if filter == of => Filter::Queue,
            _ if filter == of => Filter::All,
            _ => of,
        };
        let command = format!("filter={}", next.title().to_lowercase());
        let count = count.to_string();
        let view = tile(
            icon,
            &color(of),
            &count,
            of.title(),
            &command,
            of == filter,
            c,
        );
        let tip = match (of, figures.longest) {
            (Filter::InProgress, Some(age)) => {
                Some(format!("Oldest running for {}", time::duration(age)))
            }
            _ => tips::meaning(of).map(String::from),
        };
        view.setToolTip(tip.map(|t| NSString::from_str(&t)).as_deref());
        tiles.addArrangedSubview(&view);
    }
}
