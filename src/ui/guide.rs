//! The short welcome tour shown on first launch.

use super::{Controller, widgets};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::*;

const SEEN_KEY: &str = "seenGuide";

/// (symbol, title, text)
const STEPS: [(&str, &str, &str); 4] = [
    (
        "folder.badge.plus",
        "Add your projects",
        "Press ⌘O or drag a folder that contains .beads onto the sidebar. \
         Sprints appear under each project, and the path at the top takes you back.",
    ),
    (
        "line.3.horizontal.decrease",
        "See what matters",
        "Click a tile or a colour of the bar above the list to show that state. \
         Click a status, priority or sprint in the list to filter by it. \
         Right-click a column header for text, number or regular expression filters.",
    ),
    (
        "square.and.pencil",
        "Edit in place",
        "Change any field in the panel on the right, or right-click a task. \
         Return renames, S sets status, P priority, C creates. ⌘Z undoes.",
    ),
    (
        "clock.arrow.circlepath",
        "Stay in control",
        "⌘Y lists recent changes. Edits are written by bd on this Mac only, \
         nothing is pushed, and risky actions always ask first.",
    ),
];

impl Controller {
    pub(super) fn show_guide_once(&self) {
        if !NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(SEEN_KEY)) {
            self.show_guide();
        }
    }

    pub(super) fn show_guide(&self) {
        if self.ivars().guide.borrow().is_some() {
            return;
        }
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(480.0, 380.0));
        // SAFETY: kept alive in `Ivars` until the sheet is dismissed.
        let sheet = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(self.mtm()),
                frame,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { sheet.setReleasedWhenClosed(false) };
        // Quit must keep working while the sheet is open.
        sheet.setPreventsApplicationTerminationWhenModal(false);
        *self.ivars().guide.borrow_mut() = Some(sheet.clone());
        self.guide_page(0);
        self.ui().window.beginSheet_completionHandler(&sheet, None);
    }

    pub(super) fn guide_page(&self, page: usize) {
        let Some(sheet) = self.ivars().guide.borrow().clone() else {
            return;
        };
        let Some(&(icon, title, text)) = STEPS.get(page) else {
            return self.close_guide();
        };
        self.ivars().page.set(page);
        let mtm = self.mtm();
        let content = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(480.0, 380.0)),
        );

        let symbol = NSImageView::new(mtm);
        let configuration =
            NSImageSymbolConfiguration::configurationWithPointSize_weight(54.0, unsafe {
                NSFontWeightLight
            });
        symbol.setImage(
            widgets::symbol(icon)
                .and_then(|i| i.imageWithSymbolConfiguration(&configuration))
                .as_deref(),
        );
        symbol.setContentTintColor(Some(&NSColor::controlAccentColor()));

        let count = widgets::label(
            &format!("STEP {} OF {}", page + 1, STEPS.len()),
            10.0,
            &NSColor::tertiaryLabelColor(),
            self,
        );
        let heading = widgets::label(title, 24.0, &NSColor::labelColor(), self);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(24.0)));
        let body = widgets::paragraph(text, self);
        body.setFont(Some(&NSFont::systemFontOfSize(14.0)));
        body.setTextColor(Some(&NSColor::secondaryLabelColor()));
        body.setAlignment(NSTextAlignment::Center);
        body.setSelectable(false);
        body.setPreferredMaxLayoutWidth(370.0);

        let dots: String = (0..STEPS.len())
            .map(|i| if i == page { "●" } else { "○" })
            .collect::<Vec<_>>()
            .join("  ");
        let dots = widgets::label(&dots, 10.0, &NSColor::controlAccentColor(), self);

        let button = |title: &str, action| {
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(self),
                    Some(action),
                    mtm,
                )
            };
            button.setControlSize(NSControlSize::Large);
            button
        };
        let last = page + 1 == STEPS.len();
        let skip = button("Skip", sel!(guideSkip:));
        skip.setBordered(false);
        skip.setKeyEquivalent(ns_string!("\u{1b}"));
        skip.setHidden(last);
        let back = button("Back", sel!(guideBack:));
        back.setHidden(page == 0);
        let next = button(
            if last { "Get Started" } else { "Continue" },
            sel!(guideNext:),
        );
        next.setKeyEquivalent(ns_string!("\r"));

        let views: [&NSView; 7] = [&symbol, &count, &heading, &body, &dots, &skip, &back];
        for view in views.into_iter().chain([&***next]) {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            content.addSubview(view);
        }
        let center = content.centerXAnchor();
        widgets::pin(&[
            symbol
                .topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 44.0),
            symbol.centerXAnchor().constraintEqualToAnchor(&center),
            symbol.heightAnchor().constraintEqualToConstant(72.0),
            count
                .topAnchor()
                .constraintEqualToAnchor_constant(&symbol.bottomAnchor(), 24.0),
            count.centerXAnchor().constraintEqualToAnchor(&center),
            heading
                .topAnchor()
                .constraintEqualToAnchor_constant(&count.bottomAnchor(), 8.0),
            heading.centerXAnchor().constraintEqualToAnchor(&center),
            body.topAnchor()
                .constraintEqualToAnchor_constant(&heading.bottomAnchor(), 12.0),
            body.centerXAnchor().constraintEqualToAnchor(&center),
            body.widthAnchor().constraintEqualToConstant(370.0),
            dots.centerXAnchor().constraintEqualToAnchor(&center),
            dots.bottomAnchor()
                .constraintEqualToAnchor_constant(&next.topAnchor(), -22.0),
            next.bottomAnchor()
                .constraintEqualToAnchor_constant(&content.bottomAnchor(), -22.0),
            next.trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -22.0),
            next.widthAnchor()
                .constraintGreaterThanOrEqualToConstant(120.0),
            back.centerYAnchor()
                .constraintEqualToAnchor(&next.centerYAnchor()),
            back.trailingAnchor()
                .constraintEqualToAnchor_constant(&next.leadingAnchor(), -8.0),
            skip.centerYAnchor()
                .constraintEqualToAnchor(&next.centerYAnchor()),
            skip.leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 22.0),
        ]);
        sheet.setContentView(Some(&content));
        sheet.setDefaultButtonCell(None);
    }

    pub(super) fn close_guide(&self) {
        let sheet: Option<Retained<NSWindow>> = self.ivars().guide.borrow_mut().take();
        if let Some(sheet) = sheet {
            self.ui().window.endSheet(&sheet);
            sheet.orderOut(None);
        }
        NSUserDefaults::standardUserDefaults().setBool_forKey(true, &NSString::from_str(SEEN_KEY));
    }
}
