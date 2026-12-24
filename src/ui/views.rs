//! Construction of the static view hierarchy. All widgets are stock AppKit.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSSortDescriptor, NSString, ns_string};

/// (column identifier, header, width, minimum width, sortable)
const COLUMNS: [(&str, &str, f64, f64, bool); 8] = [
    ("queue", "Step", 46.0, 40.0, true),
    ("status", "", 22.0, 22.0, true),
    ("id", "ID", 96.0, 60.0, true),
    ("title", "Title", 200.0, 160.0, true),
    ("priority", "Pri", 36.0, 32.0, true),
    ("sprint", "Sprint", 52.0, 44.0, true),
    ("started", "Start", 86.0, 74.0, true),
    ("elapsed", "Time", 76.0, 60.0, true),
];

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
}

fn pin(constraints: &[Retained<NSLayoutConstraint>]) {
    let refs: Vec<&NSLayoutConstraint> = constraints.iter().map(|c| &**c).collect();
    NSLayoutConstraint::activateConstraints(&NSArray::from_slice(&refs));
}

fn scroll_around(view: &NSView, mtm: MainThreadMarker) -> Retained<NSScrollView> {
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(200.0, 200.0));
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDocumentView(Some(view));
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll
}

pub struct Sidebar {
    pub view: Retained<NSView>,
    pub outline: Retained<NSOutlineView>,
    pub add_button: Retained<NSButton>,
}

pub fn sidebar(mtm: MainThreadMarker) -> Sidebar {
    let outline = NSOutlineView::initWithFrame(NSOutlineView::alloc(mtm), rect(220.0, 400.0));
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("name"));
    column.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
    column.setWidth(200.0);
    outline.addTableColumn(&column);
    unsafe { outline.setOutlineTableColumn(Some(&column)) };
    outline.setHeaderView(None);
    outline.setStyle(NSTableViewStyle::SourceList);
    outline.setFloatsGroupRows(false);
    outline.setColumnAutoresizingStyle(
        NSTableViewColumnAutoresizingStyle::UniformColumnAutoresizingStyle,
    );

    let scroll = scroll_around(&outline, mtm);
    scroll.setDrawsBackground(false);

    let add_button = unsafe {
        NSButton::buttonWithTitle_target_action(ns_string!("Add Folder…"), None, None, mtm)
    };
    add_button.setBordered(false);
    if let Some(image) =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(ns_string!("plus.circle"), None)
    {
        add_button.setImage(Some(&image));
        add_button.setImagePosition(NSCellImagePosition::ImageLeading);
    }
    add_button.setTranslatesAutoresizingMaskIntoConstraints(false);

    let view = NSView::initWithFrame(NSView::alloc(mtm), rect(220.0, 500.0));
    view.addSubview(&scroll);
    view.addSubview(&add_button);
    let safe = view.safeAreaLayoutGuide();
    pin(&[
        scroll
            .topAnchor()
            .constraintEqualToAnchor(&safe.topAnchor()),
        scroll
            .leadingAnchor()
            .constraintEqualToAnchor(&view.leadingAnchor()),
        scroll
            .trailingAnchor()
            .constraintEqualToAnchor(&view.trailingAnchor()),
        scroll
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&add_button.topAnchor(), -8.0),
        add_button
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&view.leadingAnchor(), 14.0),
        add_button
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&view.bottomAnchor(), -10.0),
    ]);
    Sidebar {
        view,
        outline,
        add_button,
    }
}

pub struct List {
    pub view: Retained<NSView>,
    pub summary: Retained<NSTextField>,
    pub progress: Retained<NSProgressIndicator>,
    pub filters: Retained<NSSegmentedControl>,
    pub table: Retained<NSTableView>,
    pub empty: Retained<NSTextField>,
}

pub fn list(mtm: MainThreadMarker) -> List {
    let summary = NSTextField::labelWithString(ns_string!(""), mtm);
    summary.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    summary.setTextColor(Some(&NSColor::secondaryLabelColor()));
    summary.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);

    let progress =
        NSProgressIndicator::initWithFrame(NSProgressIndicator::alloc(mtm), rect(200.0, 6.0));
    progress.setStyle(NSProgressIndicatorStyle::Bar);
    progress.setIndeterminate(false);
    progress.setControlSize(NSControlSize::Small);
    progress.setMinValue(0.0);
    progress.setMaxValue(1.0);

    let filters =
        NSSegmentedControl::initWithFrame(NSSegmentedControl::alloc(mtm), rect(400.0, 24.0));
    filters.setSegmentCount(crate::model::Filter::ALL.len() as isize);
    filters.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
    filters.setControlSize(NSControlSize::Small);
    filters.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    for (i, filter) in crate::model::Filter::ALL.iter().enumerate() {
        filters.setLabel_forSegment(&NSString::from_str(filter.title()), i as isize);
    }
    filters.setSelectedSegment(0);

    let table = NSTableView::initWithFrame(NSTableView::alloc(mtm), rect(600.0, 400.0));
    for (identifier, header, width, min_width, sortable) in COLUMNS {
        let identifier = NSString::from_str(identifier);
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &identifier);
        column.setTitle(&NSString::from_str(header));
        column.setWidth(width);
        column.setMinWidth(min_width);
        column.setResizingMask(if header == "Title" {
            NSTableColumnResizingOptions::AutoresizingMask
                | NSTableColumnResizingOptions::UserResizingMask
        } else {
            NSTableColumnResizingOptions::UserResizingMask
        });
        if sortable {
            let descriptor =
                NSSortDescriptor::sortDescriptorWithKey_ascending(Some(&identifier), true);
            column.setSortDescriptorPrototype(Some(&descriptor));
        }
        table.addTableColumn(&column);
    }
    table.setStyle(NSTableViewStyle::Inset);
    table.setUsesAlternatingRowBackgroundColors(true);
    table.setAllowsColumnReordering(false);
    table.setAllowsMultipleSelection(true);
    table.setRowHeight(24.0);
    // Section titles scroll with their rows instead of covering them.
    table.setFloatsGroupRows(false);
    table.setColumnAutoresizingStyle(
        NSTableViewColumnAutoresizingStyle::UniformColumnAutoresizingStyle,
    );

    let scroll = scroll_around(&table, mtm);
    scroll.setHasHorizontalScroller(true);

    let empty = NSTextField::labelWithString(ns_string!(""), mtm);
    empty.setTextColor(Some(&NSColor::secondaryLabelColor()));
    empty.setAlignment(NSTextAlignment::Center);
    empty.setMaximumNumberOfLines(6);
    empty.setLineBreakMode(NSLineBreakMode::ByWordWrapping);

    // A stack view closes the gap when the overview is hidden.
    let parts: [&NSView; 3] = [&summary, &progress, &filters];
    let header = NSStackView::stackViewWithViews(&NSArray::from_slice(&parts), mtm);
    header.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    header.setAlignment(NSLayoutAttribute::Leading);
    header.setSpacing(8.0);

    let view = NSView::initWithFrame(NSView::alloc(mtm), rect(700.0, 500.0));
    let children: [&NSView; 3] = [&header, &scroll, &empty];
    for child in children {
        child.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.addSubview(child);
    }
    for child in [&summary, &empty] {
        child.setContentCompressionResistancePriority_forOrientation(
            250.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
    }
    filters.setContentCompressionResistancePriority_forOrientation(
        490.0,
        NSLayoutConstraintOrientation::Horizontal,
    );
    let safe = view.safeAreaLayoutGuide();
    pin(&[
        header
            .topAnchor()
            .constraintEqualToAnchor_constant(&safe.topAnchor(), 8.0),
        header
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&view.leadingAnchor(), 16.0),
        header
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&view.trailingAnchor(), -16.0),
        summary
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor(&header.widthAnchor()),
        progress
            .widthAnchor()
            .constraintEqualToAnchor(&header.widthAnchor()),
        scroll
            .topAnchor()
            .constraintEqualToAnchor_constant(&header.bottomAnchor(), 8.0),
        scroll
            .leadingAnchor()
            .constraintEqualToAnchor(&view.leadingAnchor()),
        scroll
            .trailingAnchor()
            .constraintEqualToAnchor(&view.trailingAnchor()),
        scroll
            .bottomAnchor()
            .constraintEqualToAnchor(&view.bottomAnchor()),
        empty
            .centerXAnchor()
            .constraintEqualToAnchor(&scroll.centerXAnchor()),
        empty
            .centerYAnchor()
            .constraintEqualToAnchor(&scroll.centerYAnchor()),
        empty
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&scroll.widthAnchor(), -40.0),
    ]);
    List {
        view,
        summary,
        progress,
        filters,
        table,
        empty,
    }
}

pub struct Detail {
    pub view: Retained<NSView>,
    pub text: Retained<NSTextView>,
}

pub fn detail(mtm: MainThreadMarker) -> Detail {
    // The factory wires up resizing and wrapping inside the scroll view.
    let scroll = NSTextView::scrollableTextView(mtm);
    let text = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
        .expect("scrollableTextView has a text view");
    text.setEditable(false);
    text.setSelectable(true);
    text.setDrawsBackground(false);
    text.setTextContainerInset(NSSize::new(12.0, 12.0));
    scroll.setDrawsBackground(false);
    scroll.setTranslatesAutoresizingMaskIntoConstraints(false);

    let view = NSView::initWithFrame(NSView::alloc(mtm), rect(340.0, 500.0));
    view.addSubview(&scroll);
    let safe = view.safeAreaLayoutGuide();
    pin(&[
        scroll
            .topAnchor()
            .constraintEqualToAnchor(&safe.topAnchor()),
        scroll
            .leadingAnchor()
            .constraintEqualToAnchor(&view.leadingAnchor()),
        scroll
            .trailingAnchor()
            .constraintEqualToAnchor(&view.trailingAnchor()),
        scroll
            .bottomAnchor()
            .constraintEqualToAnchor(&view.bottomAnchor()),
    ]);
    Detail { view, text }
}

/// Table cell: a label, optionally preceded by an SF Symbol.
pub fn cell(
    identifier: &NSString,
    with_image: bool,
    mtm: MainThreadMarker,
) -> Retained<NSTableCellView> {
    let cell = NSTableCellView::initWithFrame(NSTableCellView::alloc(mtm), rect(100.0, 24.0));
    cell.setIdentifier(Some(identifier));

    let label = NSTextField::labelWithString(ns_string!(""), mtm);
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    cell.addSubview(&label);
    unsafe { cell.setTextField(Some(&label)) };

    let mut constraints = vec![
        label
            .centerYAnchor()
            .constraintEqualToAnchor(&cell.centerYAnchor()),
        label
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -2.0),
    ];
    if with_image {
        let image = NSImageView::initWithFrame(NSImageView::alloc(mtm), rect(16.0, 16.0));
        image.setTranslatesAutoresizingMaskIntoConstraints(false);
        cell.addSubview(&image);
        unsafe { cell.setImageView(Some(&image)) };
        constraints.extend([
            image
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
            image
                .centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor()),
            image.widthAnchor().constraintEqualToConstant(16.0),
            label
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&image.trailingAnchor(), 5.0),
        ]);
    } else {
        constraints.push(
            label
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 2.0),
        );
    }
    pin(&constraints);
    cell
}

fn item(
    menu: &NSMenu,
    title: &str,
    action: objc2::runtime::Sel,
    key: &str,
    mtm: MainThreadMarker,
) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(action),
            &NSString::from_str(key),
        )
    };
    menu.addItem(&item);
    item
}

fn submenu(bar: &NSMenu, title: &str, mtm: MainThreadMarker) -> Retained<NSMenu> {
    let holder = NSMenuItem::new(mtm);
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
    holder.setSubmenu(Some(&menu));
    bar.addItem(&holder);
    menu
}

/// Items without an explicit target travel the responder chain, which ends
/// at the application delegate (our controller).
pub fn main_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let bar = NSMenu::new(mtm);

    let app = submenu(&bar, "Beads Viewer", mtm);
    item(
        &app,
        "About Beads Viewer",
        sel!(orderFrontStandardAboutPanel:),
        "",
        mtm,
    );
    app.addItem(&NSMenuItem::separatorItem(mtm));
    item(&app, "Settings…", sel!(showSettings:), ",", mtm);
    app.addItem(&NSMenuItem::separatorItem(mtm));
    item(&app, "Hide Beads Viewer", sel!(hide:), "h", mtm);
    item(&app, "Quit Beads Viewer", sel!(terminate:), "q", mtm);

    let file = submenu(&bar, "File", mtm);
    item(&file, "Add Project Folder…", sel!(addProject:), "o", mtm);
    item(&file, "Refresh", sel!(refresh:), "r", mtm);
    file.addItem(&NSMenuItem::separatorItem(mtm));
    item(&file, "Settings…", sel!(showSettings:), "", mtm);
    item(&file, "Close Window", sel!(performClose:), "w", mtm);

    let edit = submenu(&bar, "Edit", mtm);
    item(&edit, "Copy", sel!(copy:), "c", mtm);
    item(&edit, "Copy Task ID", sel!(copyIssueId:), "C", mtm);
    item(&edit, "Select All", sel!(selectAll:), "a", mtm);
    edit.addItem(&NSMenuItem::separatorItem(mtm));
    item(&edit, "Find", sel!(focusSearch:), "f", mtm);

    let view = submenu(&bar, "View", mtm);
    item(&view, "Toggle Sidebar", sel!(toggleSidebar:), "s", mtm).setKeyEquivalentModifierMask(
        NSEventModifierFlags::Command | NSEventModifierFlags::Control,
    );
    item(&view, "Toggle Details", sel!(toggleInspector:), "i", mtm)
        .setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Option);

    let window = submenu(&bar, "Window", mtm);
    item(&window, "Minimize", sel!(performMiniaturize:), "m", mtm);
    item(&window, "Show Main Window", sel!(showMainWindow:), "0", mtm);
    bar
}
