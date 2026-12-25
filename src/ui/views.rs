//! Construction of the static view hierarchy. All widgets are stock AppKit.

use super::header::Bar;
use super::table::TaskTable;
use super::widgets::pin;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSSortDescriptor, NSString, ns_string};

/// (column identifier, header, width, minimum width, sortable)
pub const COLUMNS: [(&str, &str, f64, f64, bool); 8] = [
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

pub fn scroll_around(view: &NSView, mtm: MainThreadMarker) -> Retained<NSScrollView> {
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
    pub notice: Retained<NSTextField>,
    pub bar: Retained<Bar>,
    pub tiles: Retained<NSStackView>,
    pub table: Retained<NSTableView>,
    pub empty: Retained<NSTextField>,
    pub rules: Retained<NSStackView>,
}

pub fn list(mtm: MainThreadMarker) -> List {
    let notice = NSTextField::labelWithString(ns_string!(""), mtm);
    notice.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    notice.setTextColor(Some(&NSColor::systemRedColor()));
    notice.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    notice.setHidden(true);

    let bar = Bar::new(mtm);
    let tiles = NSStackView::stackViewWithViews(&NSArray::new(), mtm);
    tiles.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    tiles.setDistribution(NSStackViewDistribution::FillEqually);
    tiles.setSpacing(6.0);
    // Tiles get narrower with the list instead of widening it.
    tiles.setClippingResistancePriority_forOrientation(
        250.0,
        NSLayoutConstraintOrientation::Horizontal,
    );

    // Return renames as in Finder.
    let table = TaskTable::new(rect(600.0, 400.0), sel!(renameTask:), mtm).into_super();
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

    let rules = NSStackView::stackViewWithViews(&NSArray::new(), mtm);
    rules.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    rules.setSpacing(6.0);
    rules.setTranslatesAutoresizingMaskIntoConstraints(false);
    // Many filters scroll sideways instead of widening the window.
    let filters = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(600.0, 28.0));
    filters.setDrawsBackground(false);
    filters.setVerticalScrollElasticity(NSScrollElasticity::None);
    filters.setDocumentView(Some(&rules));
    let clip = filters.contentView();
    pin(&[
        filters.heightAnchor().constraintEqualToConstant(28.0),
        rules.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        rules
            .leadingAnchor()
            .constraintEqualToAnchor(&clip.leadingAnchor()),
        rules
            .heightAnchor()
            .constraintEqualToAnchor(&clip.heightAnchor()),
        rules
            .widthAnchor()
            .constraintGreaterThanOrEqualToAnchor(&clip.widthAnchor()),
    ]);

    // A stack view closes the gap when the overview is hidden.
    let parts: [&NSView; 4] = [&notice, &tiles, &bar, &filters];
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
    for child in [&notice, &empty] {
        child.setContentCompressionResistancePriority_forOrientation(
            250.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
    }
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
        notice
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor(&header.widthAnchor()),
        tiles
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor(&header.widthAnchor()),
        filters
            .widthAnchor()
            .constraintEqualToAnchor(&header.widthAnchor()),
        bar.widthAnchor()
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
        notice,
        bar,
        tiles,
        table,
        empty,
        rules,
    }
}

/// Lays the pages of the middle pane over each other; one shows at a time.
pub fn pages(pages: &[&NSView], mtm: MainThreadMarker) -> Retained<NSView> {
    let view = NSView::initWithFrame(NSView::alloc(mtm), rect(700.0, 500.0));
    for page in pages {
        page.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.addSubview(page);
        pin(&[
            page.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            page.bottomAnchor()
                .constraintEqualToAnchor(&view.bottomAnchor()),
            page.leadingAnchor()
                .constraintEqualToAnchor(&view.leadingAnchor()),
            page.trailingAnchor()
                .constraintEqualToAnchor(&view.trailingAnchor()),
        ]);
    }
    view
}

pub struct Detail {
    pub view: Retained<NSView>,
    pub scroll: Retained<NSScrollView>,
    pub document: Retained<Flipped>,
}

/// An empty view whose content starts at the top, for scroll views.
pub fn flipped(mtm: MainThreadMarker) -> Retained<Flipped> {
    let this = Flipped::alloc(mtm).set_ivars(());
    // SAFETY: plain NSView init.
    unsafe { msg_send![super(this), init] }
}

define_class!(
    // SAFETY: only changes the coordinate direction of NSView; no Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    /// Scrolled content starts at the top, not at the bottom.
    pub struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

pub fn detail(mtm: MainThreadMarker) -> Detail {
    let document = flipped(mtm);
    let scroll = scroll_around(&document, mtm);
    scroll.setDrawsBackground(false);
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    let clip = scroll.contentView();

    let view = NSView::initWithFrame(NSView::alloc(mtm), rect(340.0, 500.0));
    view.addSubview(&scroll);
    let safe = view.safeAreaLayoutGuide();
    pin(&[
        document
            .topAnchor()
            .constraintEqualToAnchor(&clip.topAnchor()),
        document
            .leadingAnchor()
            .constraintEqualToAnchor(&clip.leadingAnchor()),
        document
            .widthAnchor()
            .constraintEqualToAnchor(&clip.widthAnchor()),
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
    Detail {
        view,
        scroll,
        document,
    }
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
    holder.setTitle(&NSString::from_str(title));
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
    holder.setSubmenu(Some(&menu));
    bar.addItem(&holder);
    menu
}

/// Items without an explicit target travel the responder chain, which ends
/// at the application delegate (our controller).
pub fn main_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let bar = NSMenu::new(mtm);

    let app = submenu(&bar, "Beads Tasks", mtm);
    item(
        &app,
        "About Beads Tasks",
        sel!(orderFrontStandardAboutPanel:),
        "",
        mtm,
    );
    app.addItem(&NSMenuItem::separatorItem(mtm));
    item(&app, "Settings…", sel!(showSettings:), ",", mtm);
    app.addItem(&NSMenuItem::separatorItem(mtm));
    let services = submenu(&app, "Services", mtm);
    NSApplication::sharedApplication(mtm).setServicesMenu(Some(&services));
    app.addItem(&NSMenuItem::separatorItem(mtm));
    item(&app, "Hide Beads Tasks", sel!(hide:), "h", mtm);
    item(&app, "Hide Others", sel!(hideOtherApplications:), "h", mtm)
        .setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Option);
    item(&app, "Show All", sel!(unhideAllApplications:), "", mtm);
    app.addItem(&NSMenuItem::separatorItem(mtm));
    item(&app, "Quit Beads Tasks", sel!(terminate:), "q", mtm);

    let file = submenu(&bar, "File", mtm);
    item(&file, "New Task…", sel!(newTask:), "n", mtm);
    file.addItem(&NSMenuItem::separatorItem(mtm));
    item(&file, "Add Project Folder…", sel!(addProject:), "o", mtm);
    item(&file, "Refresh", sel!(refresh:), "r", mtm);
    file.addItem(&NSMenuItem::separatorItem(mtm));
    item(&file, "Settings…", sel!(showSettings:), "", mtm);
    item(&file, "Close Window", sel!(performClose:), "w", mtm);

    let edit = submenu(&bar, "Edit", mtm);
    item(&edit, "Undo", sel!(undo:), "z", mtm);
    item(&edit, "Redo", sel!(redo:), "Z", mtm);
    edit.addItem(&NSMenuItem::separatorItem(mtm));
    item(&edit, "Cut", sel!(cut:), "x", mtm);
    item(&edit, "Copy", sel!(copy:), "c", mtm);
    item(&edit, "Paste", sel!(paste:), "v", mtm);
    item(&edit, "Copy Task ID", sel!(copyIssueId:), "C", mtm);
    item(&edit, "Select All", sel!(selectAll:), "a", mtm);
    edit.addItem(&NSMenuItem::separatorItem(mtm));
    item(&edit, "Find in List…", sel!(focusSearch:), "f", mtm);

    let task = submenu(&bar, "Task", mtm);
    item(&task, "Edit Title", sel!(renameTask:), "e", mtm);
    item(&task, "Edit Description", sel!(editDescription:), "E", mtm);
    item(&task, "Mark as Done…", sel!(closeTasks:), "\r", mtm)
        .setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Shift);
    task.addItem(&NSMenuItem::separatorItem(mtm));
    item(&task, "Change Status…", sel!(chooseStatus:), "", mtm);
    item(&task, "Change Priority…", sel!(choosePriority:), "", mtm);
    task.addItem(&NSMenuItem::separatorItem(mtm));
    item(&task, "Delete…", sel!(deleteTasks:), "\u{8}", mtm);

    let view = submenu(&bar, "View", mtm);
    item(&view, "Search or Run…", sel!(showPalette:), "k", mtm);
    item(&view, "Add Filter", sel!(addFilter:), "F", mtm);
    view.addItem(&NSMenuItem::separatorItem(mtm));
    item(&view, "Overview", sel!(showOverview:), "1", mtm);
    item(&view, "Back", sel!(goBack:), "[", mtm);
    item(&view, "Forward", sel!(goForward:), "]", mtm);
    view.addItem(&NSMenuItem::separatorItem(mtm));
    item(&view, "Hide Sidebar", sel!(switchSidebar:), "s", mtm).setKeyEquivalentModifierMask(
        NSEventModifierFlags::Command | NSEventModifierFlags::Control,
    );
    item(&view, "Hide Details", sel!(switchDetails:), "i", mtm)
        .setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Option);
    view.addItem(&NSMenuItem::separatorItem(mtm));
    item(
        &view,
        "Enter Full Screen",
        sel!(toggleFullScreen:),
        "f",
        mtm,
    )
    .setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Control);

    let window = submenu(&bar, "Window", mtm);
    item(&window, "Minimize", sel!(performMiniaturize:), "m", mtm);
    item(&window, "Zoom", sel!(performZoom:), "", mtm);
    window.addItem(&NSMenuItem::separatorItem(mtm));
    item(&window, "Show Main Window", sel!(showMainWindow:), "0", mtm);
    item(&window, "Activity", sel!(showActivity:), "y", mtm);
    window.addItem(&NSMenuItem::separatorItem(mtm));
    item(
        &window,
        "Bring All to Front",
        sel!(arrangeInFront:),
        "",
        mtm,
    );
    // The system appends the open windows here.
    NSApplication::sharedApplication(mtm).setWindowsMenu(Some(&window));

    let help = submenu(&bar, "Help", mtm);
    item(&help, "Beads Tasks Help", sel!(openHelp:), "?", mtm);
    item(&help, "Welcome Guide", sel!(showGuide:), "", mtm);
    help.addItem(&NSMenuItem::separatorItem(mtm));
    item(&help, "Release Notes", sel!(openReleaseNotes:), "", mtm);
    item(&help, "Report a Problem…", sel!(reportProblem:), "", mtm);
    // Adds the search field that finds menu commands.
    NSApplication::sharedApplication(mtm).setHelpMenu(Some(&help));
    bar
}
