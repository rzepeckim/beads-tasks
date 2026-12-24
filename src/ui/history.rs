//! The activity window: recent changes across all projects.

use super::{views, widgets};
use crate::journal::{self, Entry};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::{OnceCell, RefCell};

/// (column identifier, header, width)
const COLUMNS: [(&str, &str, f64); 5] = [
    ("when", "When", 118.0),
    ("project", "Project", 110.0),
    ("id", "Task", 90.0),
    ("title", "Title", 240.0),
    ("what", "Change", 320.0),
];

struct Views {
    window: Retained<NSWindow>,
    table: Retained<NSTableView>,
    origin: Retained<NSSegmentedControl>,
    search: Retained<NSSearchField>,
    empty: Retained<NSTextField>,
}

#[derive(Default)]
pub struct Data {
    views: OnceCell<Views>,
    project: RefCell<Vec<Entry>>,
    own: RefCell<Vec<Entry>>,
    rows: RefCell<Vec<Entry>>,
    /// Receives `revealEntry:` with the chosen row.
    owner: OnceCell<Retained<AnyObject>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and there is no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Data]
    pub struct History;

    unsafe impl NSObjectProtocol for History {}

    unsafe impl NSControlTextEditingDelegate for History {}

    unsafe impl NSTableViewDataSource for History {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _: &NSTableView) -> NSInteger {
            self.ivars().rows.borrow().len() as NSInteger
        }
    }

    unsafe impl NSTableViewDelegate for History {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn cell(
            &self,
            table: &NSTableView,
            column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            column.and_then(|column| self.make_cell(table, column, row as usize))
        }
    }

    impl History {
        #[unsafe(method(historyChanged:))]
        fn changed(&self, _: Option<&AnyObject>) {
            self.refresh();
        }

        #[unsafe(method(openEntry:))]
        fn open(&self, _: Option<&AnyObject>) {
            let row = self.views().table.clickedRow();
            if let Some(owner) = self.ivars().owner.get()
                && row >= 0
            {
                let number = NSNumber::new_isize(row);
                let app = NSApplication::sharedApplication(self.mtm());
                unsafe { app.sendAction_to_from(sel!(revealEntry:), Some(owner), Some(&number)) };
            }
        }
    }
);

impl History {
    pub fn new(owner: Retained<AnyObject>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Data::default());
        // SAFETY: plain NSObject init.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().owner.set(owner);
        this.build();
        this
    }

    fn views(&self) -> &Views {
        self.ivars().views.get().expect("built in new")
    }

    fn build(&self) {
        let mtm = self.mtm();
        let size = NSSize::new(900.0, 520.0);
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), size);
        // SAFETY: kept alive by `History`, so it must not release itself.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable
                    | NSWindowStyleMask::Miniaturizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("Activity"));
        window.setContentMinSize(NSSize::new(640.0, 320.0));

        let origin = NSSegmentedControl::initWithFrame(NSSegmentedControl::alloc(mtm), frame);
        origin.setSegmentCount(2);
        origin.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
        origin.setLabel_forSegment(ns_string!("All changes"), 0);
        origin.setLabel_forSegment(ns_string!("Made here"), 1);
        origin.setSelectedSegment(0);
        unsafe {
            origin.setTarget(Some(self));
            origin.setAction(Some(sel!(historyChanged:)));
        }
        let search = NSSearchField::initWithFrame(NSSearchField::alloc(mtm), frame);
        search.setPlaceholderString(Some(ns_string!("Search changes")));
        unsafe {
            search.setTarget(Some(self));
            search.setAction(Some(sel!(historyChanged:)));
        }

        let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), frame);
        for (identifier, header, width) in COLUMNS {
            let column = NSTableColumn::initWithIdentifier(
                NSTableColumn::alloc(mtm),
                &NSString::from_str(identifier),
            );
            column.setTitle(&NSString::from_str(header));
            column.setWidth(width);
            table.addTableColumn(&column);
        }
        table.setStyle(NSTableViewStyle::FullWidth);
        table.setUsesAlternatingRowBackgroundColors(true);
        table.setRowHeight(24.0);
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setDoubleAction(Some(sel!(openEntry:)));
        }
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDocumentView(Some(&table));
        let empty = NSTextField::labelWithString(ns_string!("No changes yet"), mtm);
        empty.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let content = window.contentView().expect("content view");
        let children: [&NSView; 4] = [&origin, &search, &scroll, &empty];
        for child in children {
            child.setTranslatesAutoresizingMaskIntoConstraints(false);
            content.addSubview(child);
        }
        widgets::pin(&[
            origin
                .topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 12.0),
            origin
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 12.0),
            search
                .centerYAnchor()
                .constraintEqualToAnchor(&origin.centerYAnchor()),
            search
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -12.0),
            search.widthAnchor().constraintEqualToConstant(260.0),
            scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&origin.bottomAnchor(), 12.0),
            scroll
                .leadingAnchor()
                .constraintEqualToAnchor(&content.leadingAnchor()),
            scroll
                .trailingAnchor()
                .constraintEqualToAnchor(&content.trailingAnchor()),
            scroll
                .bottomAnchor()
                .constraintEqualToAnchor(&content.bottomAnchor()),
            empty
                .centerXAnchor()
                .constraintEqualToAnchor(&scroll.centerXAnchor()),
            empty
                .centerYAnchor()
                .constraintEqualToAnchor(&scroll.centerYAnchor()),
        ]);
        window.center();
        window.setFrameAutosaveName(ns_string!("activity"));
        let _ = self.ivars().views.set(Views {
            window,
            table,
            origin,
            search,
            empty,
        });
    }

    pub fn window(&self) -> &NSWindow {
        &self.views().window
    }

    pub fn set_entries(&self, project: Vec<Entry>, own: Vec<Entry>) {
        *self.ivars().project.borrow_mut() = project;
        *self.ivars().own.borrow_mut() = own;
        self.refresh();
    }

    pub fn entry(&self, row: usize) -> Option<Entry> {
        self.ivars().rows.borrow().get(row).cloned()
    }

    fn refresh(&self) {
        let views = self.views();
        let rows = journal::merged(
            self.ivars().project.borrow().clone(),
            self.ivars().own.borrow().clone(),
            views.origin.selectedSegment() == 1,
            &views.search.stringValue().to_string(),
        );
        views.empty.setHidden(!rows.is_empty());
        *self.ivars().rows.borrow_mut() = rows;
        views.table.reloadData();
    }

    fn make_cell(
        &self,
        table: &NSTableView,
        column: &NSTableColumn,
        row: usize,
    ) -> Option<Retained<NSView>> {
        let identifier = column.identifier();
        let name = identifier.to_string();
        let entry = self.entry(row)?;
        let cell = unsafe { table.makeViewWithIdentifier_owner(&identifier, None) }
            .and_then(|v| v.downcast::<NSTableCellView>().ok())
            .unwrap_or_else(|| views::cell(&identifier, name == "what", self.mtm()));
        let value = match name.as_str() {
            "when" => super::detail::short_date_time(&crate::time::format(entry.at)),
            "project" => entry.project.clone(),
            "id" => entry.id.clone(),
            "title" => entry.title.clone(),
            _ => entry.what.clone(),
        };
        if let Some(label) = unsafe { cell.textField() } {
            label.setStringValue(&NSString::from_str(&value));
            label.setTextColor(Some(&*if matches!(name.as_str(), "title" | "what") {
                NSColor::labelColor()
            } else {
                NSColor::secondaryLabelColor()
            }));
        }
        if let Some(image) = unsafe { cell.imageView() } {
            // A hand marks what was done in this app.
            let symbol = if entry.manual {
                "hand.point.up.left"
            } else {
                "clock"
            };
            image.setImage(widgets::symbol(symbol).as_deref());
            image.setContentTintColor(Some(&*if entry.manual {
                NSColor::controlAccentColor()
            } else {
                NSColor::tertiaryLabelColor()
            }));
        }
        cell.setToolTip(Some(&NSString::from_str(&value)));
        Some(cell.into_super())
    }
}
