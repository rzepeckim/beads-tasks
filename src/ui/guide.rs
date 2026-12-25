//! The welcome tour: bubbles that point at the real controls, one after
//! another, and can try each feature on the spot.

use super::{Controller, widgets};
use crate::filter::{Column, Operator, Rule};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::*;

const SEEN_KEY: &str = "seenGuide";
const WIDTH: f64 = 300.0;

#[derive(Clone, Copy)]
enum Spot {
    Sidebar,
    Tiles,
    Filters,
    List,
    Details,
    Search,
    Path,
}

struct Step {
    spot: Spot,
    title: &'static str,
    text: &'static str,
    /// Label of the button that demonstrates the step.
    demo: Option<&'static str>,
}

const STEPS: [Step; 7] = [
    Step {
        spot: Spot::Sidebar,
        title: "Projects and sprints",
        text: "Overview shows what is running everywhere. Below it is every \
               folder with .beads and its sprints. \
               Add one with ⌘O or drop it onto this list.",
        demo: None,
    },
    Step {
        spot: Spot::Tiles,
        title: "State at a glance",
        text: "The tiles count queued, running, blocked and finished tasks. \
               Click a tile or a colour of the bar to list only those.",
        demo: None,
    },
    Step {
        spot: Spot::Filters,
        title: "Filters stay in sight",
        text: "Press F to add one. Click any part of a filter to change the field, \
               the condition or the values.",
        demo: Some("Show an example"),
    },
    Step {
        spot: Spot::List,
        title: "Work from the keyboard",
        text: "S sets status, P priority, C creates and Return renames. \
               Right-click for everything else. ⌘Z undoes.",
        demo: None,
    },
    Step {
        spot: Spot::Details,
        title: "Details, editable in place",
        text: "Description, dependencies, comments and a timeline of the selected \
               task. ⌥⌘I hides this panel.",
        demo: None,
    },
    Step {
        spot: Spot::Search,
        title: "Search or run",
        text: "⌘K finds a task of any project and runs any command. ⌘F narrows \
               this list to what you type.",
        demo: Some("Open ⌘K"),
    },
    Step {
        spot: Spot::Path,
        title: "Where you are",
        text: "Click the path to switch project or sprint. ⌘[ goes back, and ⌘Y \
               lists recent changes.",
        demo: Some("Show activity"),
    },
];

impl Controller {
    /// The tour points at tasks, so it waits for a project to be loaded.
    pub(super) fn show_guide_once(&self) {
        // Pictures for the docs ask for the tour themselves.
        if cfg!(debug_assertions) && std::env::var_os("BEADS_SNAPSHOT").is_some() {
            return;
        }
        let seen = NSUserDefaults::standardUserDefaults().boolForKey(&NSString::from_str(SEEN_KEY));
        if !seen && self.ivars().state.borrow().snapshot().is_some() {
            self.show_guide();
        }
    }

    pub(super) fn show_guide(&self) {
        if self.ivars().guide.borrow().is_none() {
            self.guide_page(0);
        }
    }

    /// The control a step points at, and the part of it to point at.
    fn guide_anchor(&self, spot: Spot) -> (Retained<NSView>, NSRect, NSRectEdge) {
        let ui = self.ui();
        let (view, edge): (Retained<NSView>, _) = match spot {
            Spot::Sidebar => (
                ui.outline.clone().into_super().into_super().into_super(),
                NSRectEdge::MaxX,
            ),
            Spot::Tiles => (ui.tiles.clone().into_super(), NSRectEdge::MinY),
            Spot::Filters => (ui.rules.clone().into_super(), NSRectEdge::MinY),
            Spot::List => (ui.table.clone().into_super().into_super(), NSRectEdge::MinY),
            Spot::Details => (ui.inspector.clone().into_super(), NSRectEdge::MinX),
            // Search is a toolbar item and has no view of its own to point at.
            Spot::Search | Spot::Path => {
                (ui.path.clone().into_super().into_super(), NSRectEdge::MinY)
            }
        };
        let mut rect = view.bounds();
        match spot {
            Spot::Sidebar => rect.size.height = 90.0,
            // The first row, not the middle of an empty list.
            Spot::List => rect.size.height = 60.0,
            Spot::Filters => rect.size.width = 70.0,
            Spot::Details => rect.size.height = 200.0,
            _ => {}
        }
        // Edges are meant as seen on screen; a flipped view counts downwards.
        let edge = match edge {
            NSRectEdge::MinY if view.isFlipped() => NSRectEdge::MaxY,
            other => other,
        };
        (view, rect, edge)
    }

    /// Shows the panel a step is about.
    fn guide_prepare(&self, spot: Spot) {
        // The rest of the tour is about the tasks of one project.
        if self.on_overview() && !matches!(spot, Spot::Sidebar) {
            self.browse(None);
        }
        if matches!(spot, Spot::Details) {
            self.open_details();
        }
        if matches!(spot, Spot::List | Spot::Details) && self.ui().table.selectedRow() < 0 {
            let first = {
                let state = self.ivars().state.borrow();
                (0..state.rows.len()).find(|&row| state.issue_at(row).is_some())
            };
            if let Some(row) = first {
                self.ui().table.selectRowIndexes_byExtendingSelection(
                    &NSIndexSet::indexSetWithIndex(row),
                    false,
                );
            }
        }
        self.ui().window.layoutIfNeeded();
    }

    pub(super) fn guide_page(&self, page: usize) {
        self.guide_clear();
        let Some(step) = STEPS.get(page) else {
            return self.close_guide();
        };
        self.ivars().page.set(page);
        self.guide_prepare(step.spot);
        let mtm = self.mtm();

        let count = widgets::label(
            &format!("{} of {}", page + 1, STEPS.len()),
            11.0,
            &NSColor::secondaryLabelColor(),
            self,
        );
        let heading = widgets::label(step.title, 15.0, &NSColor::labelColor(), self);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(15.0)));
        let body = widgets::paragraph(step.text, self);
        body.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        body.setSelectable(false);
        body.setPreferredMaxLayoutWidth(WIDTH - 32.0);

        let button = |title: &str, action| {
            // SAFETY: the controller implements every guide action.
            unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(self),
                    Some(action),
                    mtm,
                )
            }
        };
        let last = page + 1 == STEPS.len();
        let next = button(if last { "Done" } else { "Next" }, sel!(guideNext:));
        next.setKeyEquivalent(ns_string!("\r"));
        let back = button("Back", sel!(guideBack:));
        back.setHidden(page == 0);
        let skip = button("End tour", sel!(guideSkip:));
        skip.setBordered(false);
        skip.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        skip.setKeyEquivalent(ns_string!("\u{1b}"));
        skip.setHidden(last);
        let demo = button(step.demo.unwrap_or(""), sel!(guideTry:));

        let content = NSView::new(mtm);
        let mut column: Vec<&NSView> = vec![&count, &heading, &body];
        if step.demo.is_some() {
            column.push(&demo);
        }
        let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(&column), mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(8.0);
        let row: [&NSView; 3] = [&skip, &back, &next];
        for view in row.into_iter().chain([&**stack]) {
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
            content.addSubview(view);
        }
        widgets::pin(&[
            content.widthAnchor().constraintEqualToConstant(WIDTH),
            stack
                .topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 16.0),
            stack
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 16.0),
            stack
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -16.0),
            next.topAnchor()
                .constraintEqualToAnchor_constant(&stack.bottomAnchor(), 16.0),
            next.trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -16.0),
            next.bottomAnchor()
                .constraintEqualToAnchor_constant(&content.bottomAnchor(), -14.0),
            back.centerYAnchor()
                .constraintEqualToAnchor(&next.centerYAnchor()),
            back.trailingAnchor()
                .constraintEqualToAnchor_constant(&next.leadingAnchor(), -8.0),
            skip.centerYAnchor()
                .constraintEqualToAnchor(&next.centerYAnchor()),
            skip.leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 16.0),
        ]);

        let controller = NSViewController::new(mtm);
        controller.setView(&content);
        let popover = NSPopover::new(mtm);
        popover.setContentViewController(Some(&controller));
        popover.setContentSize(content.fittingSize());
        // Stays while the feature it describes is being tried.
        popover.setBehavior(NSPopoverBehavior::ApplicationDefined);
        let toolbar = self.ui().window.toolbar();
        let search = toolbar.and_then(|bar| {
            let mut items = bar.items().into_iter();
            items.find(|item| item.itemIdentifier().to_string() == super::SEARCH_ITEM)
        });
        match search.filter(|_| matches!(step.spot, Spot::Search)) {
            Some(item) => popover.showRelativeToToolbarItem(&item),
            None => {
                let (view, rect, edge) = self.guide_anchor(step.spot);
                popover.showRelativeToRect_ofView_preferredEdge(rect, &view, edge);
            }
        }
        *self.ivars().guide.borrow_mut() = Some(popover);
    }

    /// The demonstration of the current step.
    pub(super) fn guide_try(&self) {
        match STEPS.get(self.ivars().page.get()).map(|s| s.spot) {
            Some(Spot::Filters) => {
                self.add_rule(Rule::new(Column::Priority, Operator::Is, "0, 1"));
            }
            Some(Spot::Search) => self.show_palette(),
            Some(Spot::Path) => self.show_activity(),
            _ => {}
        }
    }

    /// Removes the bubble and whatever its demonstration left in the list.
    fn guide_clear(&self) {
        let popover = self.ivars().guide.borrow_mut().take();
        if let Some(popover) = popover {
            popover.close();
        }
        let example = Rule::new(Column::Priority, Operator::Is, "0, 1");
        let index = {
            let state = self.ivars().state.borrow();
            state.rules.iter().position(|r| *r == example)
        };
        if index.is_some() {
            self.remove_rule(index);
        }
    }

    pub(super) fn close_guide(&self) {
        self.guide_clear();
        NSUserDefaults::standardUserDefaults().setBool_forKey(true, &NSString::from_str(SEEN_KEY));
    }

    #[cfg(debug_assertions)]
    pub(super) fn guide_window(&self) -> Option<Retained<NSWindow>> {
        let popover = self.ivars().guide.borrow().clone()?;
        popover.contentViewController()?.view().window()
    }
}
