//! The command palette (⌘K): one field that reaches every task of every
//! project and every action, from the keyboard.

use super::actions::{FORMATS, Format};
use super::{Controller, choices, widgets, with_controller};
use crate::filter::Column;
use crate::model::{Filter, Issue, Snapshot};
use crate::{edit, search, time};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;

const WIDTH: f64 = 520.0;
const HEIGHT: f64 = 460.0;
/// Seconds it takes to grow out of the toolbar field.
const GROWTH: f64 = 0.16;
const LIMIT: usize = 60;
const RECENT: usize = 5;

/// A second list reached from an entry.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Status,
    Priority,
    Sprint,
    Type,
    Assignee,
    Estimate,
    Due,
    Defer,
    Labels,
}

const GROUPS: [(Group, &str, &str); 9] = [
    (Group::Status, "Change status", "circle.lefthalf.filled"),
    (Group::Priority, "Set priority", "chevron.up.2"),
    (Group::Sprint, "Move to sprint", "flag"),
    (Group::Type, "Change type", "tag"),
    (Group::Assignee, "Assign", "person"),
    (Group::Labels, "Change labels", "number"),
    (Group::Estimate, "Set estimate", "timer"),
    (Group::Due, "Set due date", "calendar"),
    (Group::Defer, "Defer", "moon.zzz"),
];

#[derive(Clone)]
enum Action {
    /// A change of the selected tasks, or a filter tile.
    Command(String),
    /// A menu action, sent up the responder chain.
    Send(Sel),
    Filter(String),
    /// Narrows the list to the typed text.
    Narrow(String),
    Page(Group),
    New(&'static str),
    Open(PathBuf, String),
    Browse(PathBuf, Option<String>),
    Copy(Format),
    CopyListed,
    CopyPath,
    SelectAll,
    /// Sorts by a column, or restores the sections.
    Sort(Option<String>),
    ToggleColumn(String),
    Comment,
    Appearance(isize),
    RowHeight(isize),
}

#[derive(Clone)]
struct Entry {
    group: &'static str,
    title: String,
    detail: String,
    icon: Option<(&'static str, Retained<NSColor>)>,
    action: Action,
    /// Listed only once something is typed.
    typed_only: bool,
    /// Made from the typed text and dropped with it.
    made: bool,
}

impl Entry {
    fn new(
        group: &'static str,
        title: impl Into<String>,
        icon: &'static str,
        action: Action,
    ) -> Self {
        Entry {
            group,
            title: title.into(),
            detail: String::new(),
            icon: Some((icon, NSColor::secondaryLabelColor())),
            action,
            typed_only: false,
            made: false,
        }
    }

    fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    fn typed(mut self) -> Self {
        self.typed_only = true;
        self
    }
}

#[derive(Clone, Copy)]
enum Line {
    Header(&'static str),
    Item(usize),
}

#[derive(Default)]
struct Content {
    entries: Vec<Entry>,
    lines: Vec<Line>,
    page: Option<Group>,
}

struct Views {
    panel: Retained<NSPanel>,
    height: Retained<NSLayoutConstraint>,
    field: Retained<NSTextField>,
    table: Retained<NSTableView>,
}

#[derive(Default)]
pub struct Ivars {
    views: OnceCell<Views>,
    content: RefCell<Content>,
    /// Opened with Find: narrowing the list is the first choice.
    finding: Cell<bool>,
    /// There is a list the typed text can narrow.
    listed: Cell<bool>,
}

define_class!(
    // SAFETY: NSTableRowView has no subclassing requirements and no Drop.
    #[unsafe(super(NSTableRowView))]
    #[thread_kind = MainThreadOnly]
    struct PaletteRow;

    impl PaletteRow {
        /// The list never has the focus, so the system would draw it inactive.
        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, _: NSRect) {
            let bounds = self.bounds();
            let rect = NSRect::new(
                NSPoint::new(bounds.origin.x + 8.0, bounds.origin.y),
                NSSize::new(bounds.size.width - 16.0, bounds.size.height),
            );
            NSColor::labelColor().colorWithAlphaComponent(0.13).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, 7.0, 7.0).fill();
        }
    }
);

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Palette has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Palette;

    unsafe impl NSObjectProtocol for Palette {}

    unsafe impl NSWindowDelegate for Palette {
        /// A click elsewhere dismisses it, like a menu.
        #[unsafe(method(windowDidResignKey:))]
        fn resigned(&self, _: &NSNotification) {
            self.close();
        }
    }

    unsafe impl NSControlTextEditingDelegate for Palette {
        #[unsafe(method(controlTextDidChange:))]
        fn typed(&self, _: &NSNotification) {
            self.refresh();
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _: &NSControl, _: &NSTextView, command: Sel) -> Bool {
            if command == sel!(moveUp:) {
                self.step(-1);
            } else if command == sel!(moveDown:) {
                self.step(1);
            } else if command == sel!(insertNewline:) {
                self.activate();
            } else if command == sel!(insertTab:) {
                self.drill();
            } else if command == sel!(cancelOperation:) {
                if !self.leave_page() {
                    self.close();
                }
            } else if command == sel!(deleteBackward:) && self.query().is_empty() {
                return self.leave_page().into();
            } else {
                return false.into();
            }
            true.into()
        }
    }

    unsafe impl NSTextFieldDelegate for Palette {}

    unsafe impl NSTableViewDataSource for Palette {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _: &NSTableView) -> isize {
            self.ivars().content.borrow().lines.len() as isize
        }
    }

    unsafe impl NSTableViewDelegate for Palette {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view(
            &self,
            _: &NSTableView,
            _: Option<&NSTableColumn>,
            row: isize,
        ) -> Option<Retained<NSView>> {
            self.cell(row as usize)
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, _: &NSTableView, _: isize) -> Option<Retained<NSTableRowView>> {
            let row: Retained<PaletteRow> =
                unsafe { msg_send![PaletteRow::alloc(self.mtm()), init] };
            Some(row.into_super())
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn selectable(&self, _: &NSTableView, row: isize) -> bool {
            self.is_item(row)
        }
    }

    impl Palette {
        #[unsafe(method(clicked:))]
        fn clicked(&self, _: Option<&AnyObject>) {
            // A click on a heading must not run what was selected before.
            if self.is_item(self.views().table.clickedRow()) {
                self.activate();
            }
        }

        /// The pointer moves the selection, as in a menu.
        #[unsafe(method(mouseMoved:))]
        fn hovered(&self, event: &NSEvent) {
            let table = &self.views().table;
            let at = table.convertPoint_fromView(event.locationInWindow(), None);
            self.hover(table.rowAtPoint(at));
        }
    }
);

impl Palette {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.build();
        this
    }

    fn views(&self) -> &Views {
        self.ivars().views.get().expect("built on creation")
    }

    fn is_item(&self, row: isize) -> bool {
        let content = self.ivars().content.borrow();
        let line = usize::try_from(row).ok().and_then(|r| content.lines.get(r));
        matches!(line, Some(Line::Item(_)))
    }

    pub fn hover(&self, row: isize) {
        let table = &self.views().table;
        if self.is_item(row) && table.selectedRow() != row {
            let row = NSIndexSet::indexSetWithIndex(row as usize);
            table.selectRowIndexes_byExtendingSelection(&row, false);
        }
    }

    fn build(&self) {
        let mtm = self.mtm();
        let frame = NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, HEIGHT));
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled | NSWindowStyleMask::FullSizeContentView,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setTitlebarAppearsTransparent(true);
        panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        panel.setFloatingPanel(true);
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setDelegate(Some(ProtocolObject::from_ref(self)));

        let background = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
        background.setMaterial(NSVisualEffectMaterial::Popover);
        background.setState(NSVisualEffectState::Active);
        // Keeps its size while the panel around it grows.
        let content = NSView::new(mtm);
        content.setTranslatesAutoresizingMaskIntoConstraints(false);
        background.addSubview(&content);
        let height = content.heightAnchor().constraintEqualToConstant(HEIGHT);

        let glass = NSImageView::new(mtm);
        glass.setImage(widgets::symbol("magnifyingglass").as_deref());
        glass.setContentTintColor(Some(&NSColor::secondaryLabelColor()));

        let field = NSTextField::textFieldWithString(ns_string!(""), mtm);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&NSFont::systemFontOfSize(15.0)));
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(self))) };

        let line = NSBox::new(mtm);
        line.setBoxType(NSBoxType::Separator);

        let table = NSTableView::new(mtm);
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("entry"));
        column.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Inset);
        table.setRowHeight(30.0);
        table.setBackgroundColor(&NSColor::clearColor());
        table.setRefusesFirstResponder(true);
        table.setColumnAutoresizingStyle(
            NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle,
        );
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setAction(Some(sel!(clicked:)));
        }
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                <NSTrackingArea as objc2::AnyThread>::alloc(),
                NSRect::ZERO,
                NSTrackingAreaOptions::MouseMoved
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(self),
                None,
            )
        };
        table.addTrackingArea(&area);
        let scroll = NSScrollView::new(mtm);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setDocumentView(Some(&table));

        let hint = NSTextField::labelWithString(ns_string!("⇥ task actions"), mtm);
        hint.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        hint.setTextColor(Some(&NSColor::secondaryLabelColor()));

        let parts: [&NSView; 5] = [&glass, &field, &line, &scroll, &hint];
        for part in parts {
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
            content.addSubview(part);
        }
        widgets::pin(&[
            content
                .topAnchor()
                .constraintEqualToAnchor(&background.topAnchor()),
            content
                .leadingAnchor()
                .constraintEqualToAnchor(&background.leadingAnchor()),
            content.widthAnchor().constraintEqualToConstant(WIDTH),
            height.clone(),
            glass
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 14.0),
            glass.widthAnchor().constraintEqualToConstant(16.0),
            glass
                .centerYAnchor()
                .constraintEqualToAnchor(&field.centerYAnchor()),
            field
                .topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 11.0),
            field
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&glass.trailingAnchor(), 8.0),
            field
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -18.0),
            line.topAnchor()
                .constraintEqualToAnchor_constant(&field.bottomAnchor(), 10.0),
            line.leadingAnchor()
                .constraintEqualToAnchor(&content.leadingAnchor()),
            line.trailingAnchor()
                .constraintEqualToAnchor(&content.trailingAnchor()),
            scroll
                .topAnchor()
                .constraintEqualToAnchor(&line.bottomAnchor()),
            scroll
                .leadingAnchor()
                .constraintEqualToAnchor(&content.leadingAnchor()),
            scroll
                .trailingAnchor()
                .constraintEqualToAnchor(&content.trailingAnchor()),
            scroll
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&hint.topAnchor(), -8.0),
            hint.leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 18.0),
            hint.bottomAnchor()
                .constraintEqualToAnchor_constant(&content.bottomAnchor(), -10.0),
        ]);
        panel.setContentView(Some(&background));
        let views = Views {
            panel,
            height,
            field,
            table,
        };
        let _ = self.ivars().views.set(views);
    }

    #[cfg(debug_assertions)]
    pub fn type_text(&self, text: &str) {
        self.views().field.setStringValue(&NSString::from_str(text));
        self.refresh();
    }

    #[cfg(debug_assertions)]
    pub fn row(&self) -> isize {
        self.views().table.selectedRow()
    }

    #[cfg(debug_assertions)]
    pub fn window(&self) -> &NSWindow {
        &self.views().panel
    }

    /// Grows out of the toolbar field, or closes when already open.
    /// `find` starts with a text to narrow the list to, `None` with any search.
    pub fn toggle(&self, controller: &Controller, find: Option<&str>) {
        let views = self.views();
        if views.panel.isVisible() {
            self.close();
            return;
        }
        self.ivars().finding.set(find.is_some());
        self.first_page(controller);
        if let Some(text) = find.filter(|t| !t.is_empty()) {
            views.field.setStringValue(&NSString::from_str(text));
            self.refresh();
        }
        let (from, to) = controller.palette_frames();
        views.height.setConstant(to.size.height);
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let start = from.filter(|_| !still).unwrap_or(to);
        views.panel.setFrame_display(start, true);
        views.panel.makeKeyAndOrderFront(None);
        views.panel.makeFirstResponder(Some(&views.field));
        if start != to {
            NSAnimationContext::beginGrouping();
            NSAnimationContext::currentContext().setDuration(GROWTH);
            views.panel.animator().setFrame_display(to, true);
            NSAnimationContext::endGrouping();
        }
    }

    /// Everything there is to find and to do at this moment.
    fn first_page(&self, controller: &Controller) {
        self.ivars().listed.set(!controller.on_overview());
        self.reset(controller.palette_entries(), None);
    }

    fn close(&self) {
        self.views().panel.orderOut(None);
    }

    fn reset(&self, entries: Vec<Entry>, page: Option<Group>) {
        {
            let mut content = self.ivars().content.borrow_mut();
            content.entries = entries;
            content.page = page;
        }
        let views = self.views();
        views.field.setStringValue(ns_string!(""));
        let placeholder = GROUPS
            .iter()
            .find(|g| Some(g.0) == page)
            .map_or("Search or run…".to_string(), |g| format!("{}…", g.1));
        views
            .field
            .setPlaceholderString(Some(&NSString::from_str(&placeholder)));
        self.refresh();
    }

    fn query(&self) -> String {
        self.views().field.stringValue().to_string()
    }

    /// Rebuilds the visible lines for what is typed.
    fn refresh(&self) {
        let query = self.query();
        {
            let mut content = self.ivars().content.borrow_mut();
            let Content {
                entries,
                lines,
                page,
            } = &mut *content;
            lines.clear();
            entries.retain(|e| !e.made);
            let narrows = page.is_none() && self.ivars().listed.get();
            let typed = query.trim();
            if query.trim().is_empty() {
                let mut group = "";
                for (index, entry) in entries.iter().enumerate() {
                    if entry.typed_only {
                        continue;
                    }
                    if entry.group != group {
                        group = entry.group;
                        lines.push(Line::Header(group));
                    }
                    lines.push(Line::Item(index));
                }
            } else {
                let texts: Vec<String> = entries
                    .iter()
                    // Recent tasks are listed again among all tasks.
                    .map(|e| match e.group {
                        "Recent" => String::new(),
                        _ => format!("{} {}", e.title, e.detail),
                    })
                    .collect();
                let found = page.and_then(|page| suggestion(page, typed, entries));
                if narrows || found.is_some() {
                    lines.push(Line::Item(entries.len()));
                }
                lines.extend(
                    search::rank(&query, texts.iter().map(String::as_str), LIMIT)
                        .into_iter()
                        .map(Line::Item),
                );
                let narrow = narrows.then(|| {
                    Entry::new(
                        "",
                        format!("Show only tasks with “{typed}”"),
                        "line.3.horizontal.decrease",
                        Action::Narrow(typed.to_string()),
                    )
                });
                entries.extend(narrow.or(found).map(|entry| Entry {
                    made: true,
                    ..entry
                }));
            }
        }
        self.views().table.reloadData();
        // The first line uses the typed text itself; what was found comes before it.
        let results = self.ivars().content.borrow().lines.len();
        let skip = !query.trim().is_empty() && !self.ivars().finding.get();
        let first = {
            let content = self.ivars().content.borrow();
            match content.lines.first() {
                Some(Line::Item(index)) => content.entries[*index].made,
                _ => false,
            }
        };
        self.select_from(isize::from(skip && first && results > 1), 1);
    }

    /// Selects the first item at `row` or beyond, going `direction`.
    fn select_from(&self, mut row: isize, direction: isize) {
        let table = &self.views().table;
        let content = self.ivars().content.borrow();
        let count = content.lines.len() as isize;
        for _ in 0..count {
            row = row.rem_euclid(count);
            if matches!(content.lines[row as usize], Line::Item(_)) {
                drop(content);
                table.selectRowIndexes_byExtendingSelection(
                    &NSIndexSet::indexSetWithIndex(row as usize),
                    false,
                );
                table.scrollRowToVisible(if row == 1 { 0 } else { row });
                return;
            }
            row += direction;
        }
    }

    fn step(&self, direction: isize) {
        let row = self.views().table.selectedRow();
        self.select_from(row + direction, direction);
    }

    fn selected(&self) -> Option<Action> {
        let row = self.views().table.selectedRow();
        let content = self.ivars().content.borrow();
        match content.lines.get(usize::try_from(row).ok()?)? {
            Line::Item(index) => Some(content.entries.get(*index)?.action.clone()),
            Line::Header(_) => None,
        }
    }

    fn leave_page(&self) -> bool {
        if self.ivars().content.borrow().page.is_none() {
            return false;
        }
        with_controller(|c| self.first_page(c));
        true
    }

    /// Tab on a task opens it and offers what can be done with it.
    fn drill(&self) {
        match self.selected() {
            Some(Action::Open(project, id)) => with_controller(|c| {
                c.open_in(&project, &id);
                self.first_page(c);
            }),
            Some(Action::Page(group)) => with_controller(|c| {
                self.reset(c.palette_values(group), Some(group));
            }),
            _ => {}
        }
    }

    fn activate(&self) {
        match self.selected() {
            None => {}
            Some(Action::Page(_)) => self.drill(),
            Some(action) => {
                self.close();
                with_controller(|c| c.palette_run(action));
            }
        }
    }

    fn cell(&self, row: usize) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let content = self.ivars().content.borrow();
        let cell = NSTableCellView::new(mtm);
        let title = NSTextField::labelWithString(ns_string!(""), mtm);
        widgets::shrinkable(&title);
        let detail = NSTextField::labelWithString(ns_string!(""), mtm);
        detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
        detail.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        let icon = NSImageView::new(mtm);
        match content.lines.get(row)? {
            Line::Header(name) => {
                title.setStringValue(&NSString::from_str(name));
                title.setFont(Some(&NSFont::boldSystemFontOfSize(11.0)));
                title.setTextColor(Some(&NSColor::secondaryLabelColor()));
            }
            Line::Item(index) => {
                let entry = content.entries.get(*index)?;
                title.setStringValue(&NSString::from_str(&entry.title));
                detail.setStringValue(&NSString::from_str(&entry.detail));
                if let Some((name, color)) = &entry.icon {
                    icon.setImage(widgets::tinted(name, color).as_deref());
                }
            }
        }
        let parts: [&NSView; 3] = [&icon, &title, &detail];
        for part in parts {
            part.setTranslatesAutoresizingMaskIntoConstraints(false);
            cell.addSubview(part);
        }
        let inset = if matches!(content.lines.get(row), Some(Line::Header(_))) {
            -14.0
        } else {
            8.0
        };
        widgets::pin(&[
            icon.leadingAnchor()
                .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 4.0),
            icon.widthAnchor().constraintEqualToConstant(18.0),
            icon.centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor()),
            title
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&icon.trailingAnchor(), inset),
            title
                .centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor()),
            detail
                .leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&title.trailingAnchor(), 12.0),
            detail
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -6.0),
            detail
                .centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor()),
        ]);
        Some(cell.into_super())
    }
}

/// What the typed text means on a page, unless the list already has it.
fn suggestion(page: Group, typed: &str, entries: &[Entry]) -> Option<Entry> {
    if entries.iter().any(|e| e.title.eq_ignore_ascii_case(typed)) {
        return None;
    }
    let (title, icon, command) = match page {
        Group::Assignee => (
            format!("Assign to “{typed}”"),
            "person.badge.plus",
            format!("assignee={typed}"),
        ),
        Group::Sprint => {
            let name = typed.to_lowercase().replace(char::is_whitespace, "-");
            let name = name.trim_start_matches("sprint-");
            (
                format!("New sprint “{name}”"),
                "flag",
                format!("sprint=sprint-{name}"),
            )
        }
        Group::Labels => (
            format!("Add label “{typed}”"),
            "number",
            format!("label={typed}"),
        ),
        Group::Estimate => {
            let minutes = time::parse_work(typed)?;
            (
                time::duration(minutes * 60),
                "timer",
                format!("estimate={minutes}"),
            )
        }
        Group::Due | Group::Defer => {
            let day = time::parse_day(typed)?;
            let date = day
                .parse()
                .map_or_else(|_| day.clone(), super::dialogs::days_ahead);
            let key = if page == Group::Due { "due" } else { "defer" };
            (date, "calendar", format!("{key}={day}"))
        }
        Group::Status | Group::Priority | Group::Type => return None,
    };
    Some(Entry::new("", title, icon, Action::Command(command)))
}

impl Controller {
    pub(super) fn show_palette(&self) {
        self.palette().toggle(self, None);
    }

    /// The toolbar field on the screen, and the panel that unfolds from it.
    /// Without the field the panel takes the same corner of the window.
    pub(super) fn palette_frames(&self) -> (Option<NSRect>, NSRect) {
        let ui = self.ui();
        let field = unsafe { ui.search.superview() }
            .filter(|holder| !holder.isHiddenOrHasHiddenAncestor())
            .and_then(|holder| {
                let place = holder.convertRect_toView(holder.bounds(), None);
                Some(holder.window()?.convertRectToScreen(place))
            });
        let window = ui.window.frame();
        let right = window.origin.x + window.size.width;
        let top = window.origin.y + window.size.height;
        let (mut right, top) = match field {
            Some(field) => (
                field.origin.x + field.size.width,
                field.origin.y + field.size.height,
            ),
            None => (right - 12.0, top - 12.0),
        };
        let mut height = HEIGHT;
        if let Some(screen) = ui.window.screen() {
            let visible = screen.visibleFrame();
            right = right.max(visible.origin.x + WIDTH);
            height = height.min(top - visible.origin.y).max(200.0);
        }
        let origin = NSPoint::new(right - WIDTH, top - height);
        (field, NSRect::new(origin, NSSize::new(WIDTH, height)))
    }

    /// The same window, ready to narrow the list.
    pub(super) fn find(&self) {
        // There is no list to narrow; the palette searches every project.
        if self.on_overview() {
            return self.show_palette();
        }
        let text = self.ivars().state.borrow().search.clone();
        self.palette().toggle(self, Some(&text));
    }

    pub(super) fn palette(&self) -> Retained<Palette> {
        self.ivars()
            .palette
            .get_or_init(|| Palette::new(self.mtm()))
            .clone()
    }

    /// Everything the first page offers, in the order it is listed.
    fn palette_entries(&self) -> Vec<Entry> {
        let mut list = Vec::new();
        let picked = self.ivars().state.borrow().picked.clone();
        if !picked.is_empty() {
            let group = if picked.len() == 1 {
                "Selected task"
            } else {
                "Selected tasks"
            };
            let what = match picked.as_slice() {
                [one] => one.clone(),
                many => format!("{} tasks", many.len()),
            };
            for (kind, title, icon) in GROUPS {
                list.push(
                    Entry::new(group, format!("{title}…"), icon, Action::Page(kind))
                        .detail(what.clone()),
                );
            }
            let command = |title: &str, icon, command: &str| {
                Entry::new(group, title, icon, Action::Command(command.into())).detail(what.clone())
            };
            let state = self.ivars().state.borrow();
            let one = match (picked.as_slice(), state.snapshot()) {
                ([id], Some(snapshot)) => snapshot.get(id),
                _ => None,
            };
            let status = one.map_or("", |i| &i.status);
            if status != "in_progress" {
                list.push(command("Start work", "play.circle", "status=in_progress"));
            }
            if status == "closed" || status == "in_progress" || status == "deferred" {
                list.push(command(
                    "Move back to to-do",
                    "arrow.uturn.backward",
                    "status=open",
                ));
            }
            if status != "closed" {
                list.push(command(
                    "Mark as done…",
                    "checkmark.circle",
                    "status=closed",
                ));
                list.push(command("Defer until tomorrow", "moon", "defer=1"));
            }
            if let Some(issue) = one {
                if issue.priority > 0 {
                    let up = format!("priority={}", issue.priority - 1);
                    list.push(command("Raise priority", "arrow.up", &up));
                }
                if issue.priority < 4 {
                    let down = format!("priority={}", issue.priority + 1);
                    list.push(command("Lower priority", "arrow.down", &down));
                }
            }
            drop(state);
            if picked.len() == 1 {
                if self.on_overview() {
                    list.push(
                        Entry::new(
                            group,
                            "Open in its project",
                            "arrow.up.forward.square",
                            Action::Send(sel!(openLine:)),
                        )
                        .detail("↩"),
                    );
                }
                list.push(
                    Entry::new(
                        group,
                        "Edit title",
                        "pencil",
                        Action::Send(sel!(renameTask:)),
                    )
                    .detail(what.clone()),
                );
                for text in edit::Text::ALL {
                    let title = format!("Edit {}", text.title().to_lowercase());
                    let entry = command(&title, "doc.text", &format!("edit={}", text.flag()));
                    list.push(if text == edit::Text::Description {
                        entry
                    } else {
                        entry.typed()
                    });
                }
                list.push(
                    Entry::new(group, "Write a comment", "text.bubble", Action::Comment)
                        .detail(what.clone()),
                );
            }
            for (format, title) in FORMATS {
                let entry = Entry::new(group, title, "doc.on.doc", Action::Copy(format))
                    .detail(what.clone());
                // One copy entry is enough until something is typed.
                list.push(if format == Format::Id {
                    entry
                } else {
                    entry.typed()
                });
            }
            list.push(command("Delete…", "trash", "delete"));
            if let [id] = picked.as_slice() {
                list.extend(self.palette_related(id));
            }
            // "status blocked" typed straight away, without opening a page.
            for (kind, title, _) in GROUPS {
                list.extend(self.palette_values(kind).into_iter().map(|mut entry| {
                    entry.title = format!("{title}: {}", entry.title);
                    entry.detail = what.clone();
                    entry.typed()
                }));
            }
        }

        let go = "Commands";
        let loaded = self.ivars().state.borrow().snapshot().is_some();
        if loaded {
            list.push(Entry::new(go, "New task", "plus", Action::New("task")).detail("⌘N"));
            list.push(Entry::new(
                go,
                "New sprint",
                "flag.badge.ellipsis",
                Action::New("sprint"),
            ));
        }
        // Filters, sorting and columns belong to the list of a project.
        let overview = self.on_overview() || !loaded;
        let shown = self.filter();
        for filter in Filter::ALL.into_iter().filter(|&f| !overview && f != shown) {
            list.push(Entry::new(
                go,
                format!("Show {}", filter.title()),
                "square.grid.2x2",
                Action::Command(format!("filter={}", filter.title())),
            ));
        }
        for column in Column::ALL.into_iter().filter(|_| !overview) {
            let command = format!("add={}", column.title());
            list.push(
                Entry::new(
                    go,
                    format!("Filter by {}", column.title().to_lowercase()),
                    "line.3.horizontal.decrease",
                    Action::Filter(command),
                )
                .typed(),
            );
        }
        let narrowed = {
            let state = self.ivars().state.borrow();
            !(overview || state.rules.is_empty() && state.search.is_empty())
        };
        if narrowed {
            list.push(Entry::new(
                go,
                "Clear filters",
                "xmark.circle",
                Action::Filter("clear".into()),
            ));
        }
        let switch = |pane, name| {
            let hidden = self.pane(pane).is_some_and(|p| p.isCollapsed());
            format!("{} {name}", if hidden { "Show" } else { "Hide" })
        };
        let sidebar = switch(0, "sidebar");
        let details = switch(super::DETAILS, "details");
        for (title, keys, icon, action) in [
            ("Overview", "⌘1", "square.grid.2x2", sel!(showOverview:)),
            (
                sidebar.as_str(),
                "⌃⌘S",
                "sidebar.left",
                sel!(switchSidebar:),
            ),
            (
                details.as_str(),
                "⌥⌘I",
                "sidebar.right",
                sel!(switchDetails:),
            ),
            ("Back", "⌘[", "chevron.backward", sel!(goBack:)),
            ("Forward", "⌘]", "chevron.forward", sel!(goForward:)),
            ("Undo", "⌘Z", "arrow.uturn.backward", sel!(undo:)),
            ("Redo", "⇧⌘Z", "arrow.uturn.forward", sel!(redo:)),
            ("Show project in Finder", "", "folder", sel!(revealCurrent:)),
            (
                "Activity",
                "⌘Y",
                "clock.arrow.circlepath",
                sel!(showActivity:),
            ),
            ("Refresh", "⌘R", "arrow.clockwise", sel!(refresh:)),
            (
                "Add project folder…",
                "⌘O",
                "folder.badge.plus",
                sel!(addProject:),
            ),
            ("Settings…", "", "gearshape", sel!(showSettings:)),
            ("Welcome guide", "", "questionmark.circle", sel!(showGuide:)),
            ("Documentation", "⌘?", "book", sel!(openHelp:)),
            ("Release notes", "", "sparkles", sel!(openReleaseNotes:)),
            (
                "Report a problem…",
                "",
                "exclamationmark.bubble",
                sel!(reportProblem:),
            ),
        ] {
            let here = action == sel!(showOverview:) && self.on_overview();
            if self.has_effect(action) && !here {
                list.push(Entry::new(go, title, icon, Action::Send(action)).detail(keys));
            }
        }
        let settings = self.settings();
        for (value, name) in ["system", "light", "dark"].into_iter().enumerate() {
            if value as isize != settings.appearance {
                let action = Action::Appearance(value as isize);
                let title = format!("Appearance: {name}");
                list.push(Entry::new("View", title, "circle.lefthalf.filled", action).typed());
            }
        }
        for (value, (name, _)) in super::settings::ROW_HEIGHTS.into_iter().enumerate() {
            if value as isize != settings.rows {
                let title = format!("Row height: {}", name.to_lowercase());
                let action = Action::RowHeight(value as isize);
                list.push(Entry::new("View", title, "arrow.up.and.down", action).typed());
            }
        }

        for (title, icon, action) in [
            ("Select all listed tasks", "checklist", Action::SelectAll),
            (
                "Copy listed tasks as Markdown",
                "list.bullet.clipboard",
                Action::CopyListed,
            ),
            ("Copy project folder path", "folder", Action::CopyPath),
        ]
        .into_iter()
        .filter(|_| !overview)
        {
            list.push(Entry::new(go, title, icon, action));
        }
        if !overview {
            list.extend(self.palette_view());
        }

        let state = self.ivars().state.borrow();
        let task = |group, path: &PathBuf, id: &str| {
            let project = state.projects.iter().find(|p| &p.path == path)?;
            let snapshot = project.snapshot.as_ref()?;
            let issue = snapshot.get(id)?;
            let mut entry = Entry::new(
                group,
                issue.title.clone(),
                "circle",
                Action::Open(path.clone(), id.to_string()),
            )
            .detail(format!("{id} · {}", project.name()));
            entry.icon = Some(choices::status_icon(&issue.status, snapshot.is_blocked(id)));
            Some(entry)
        };
        for place in state.trail.recent(RECENT) {
            list.extend(task("Recent", &place.project, &place.id));
        }
        for project in &state.projects {
            list.push(Entry::new(
                "Go to",
                project.name(),
                "folder",
                Action::Browse(project.path.clone(), None),
            ));
            let Some(snapshot) = &project.snapshot else {
                continue;
            };
            for sprint in snapshot.sprints() {
                let name = sprint.label.trim_start_matches("sprint-").to_string();
                list.push(
                    Entry::new(
                        "Go to",
                        format!("Sprint {name}"),
                        "flag",
                        Action::Browse(project.path.clone(), Some(sprint.label.clone())),
                    )
                    .detail(project.name())
                    .typed(),
                );
            }
        }
        for project in &state.projects {
            let Some(snapshot) = &project.snapshot else {
                continue;
            };
            for issue in &snapshot.issues {
                list.extend(task("Tasks", &project.path, &issue.id).map(Entry::typed));
            }
        }
        list
    }

    /// Sorting and columns of the list.
    fn palette_view(&self) -> Vec<Entry> {
        let mut list = Vec::new();
        let sorted = self.ivars().state.borrow().sort.is_some();
        if sorted {
            list.push(Entry::new(
                "View",
                "Reset sorting",
                "list.bullet.indent",
                Action::Sort(None),
            ));
        }
        for column in self.ui().table.tableColumns().iter() {
            let id = column.identifier().to_string();
            let name = column.title().to_string();
            if name.is_empty() {
                continue;
            }
            if column.sortDescriptorPrototype().is_some() {
                list.push(
                    Entry::new(
                        "View",
                        format!("Sort by {}", name.to_lowercase()),
                        "arrow.up.arrow.down",
                        Action::Sort(Some(id.clone())),
                    )
                    .typed(),
                );
            }
            if id != "title" {
                let verb = if column.isHidden() { "Show" } else { "Hide" };
                list.push(
                    Entry::new(
                        "View",
                        format!("{verb} column {name}"),
                        "tablecells",
                        Action::ToggleColumn(id),
                    )
                    .typed(),
                );
            }
        }
        list
    }

    /// What blocks the task, what it blocks, its parent and its sprint.
    fn palette_related(&self, id: &str) -> Vec<Entry> {
        let state = self.ivars().state.borrow();
        let Some(project) = state.projects.get(state.project) else {
            return Vec::new();
        };
        let Some(snapshot) = &project.snapshot else {
            return Vec::new();
        };
        let Some(issue) = snapshot.get(id) else {
            return Vec::new();
        };
        let link = |relation: &str, other: &Issue| {
            let mut entry = Entry::new(
                "Related",
                format!("{relation}: {}", other.title),
                "circle",
                Action::Open(project.path.clone(), other.id.clone()),
            )
            .detail(other.id.clone());
            entry.icon = Some(choices::status_icon(
                &other.status,
                snapshot.is_blocked(&other.id),
            ));
            entry
        };
        let mut list = Vec::new();
        for dependency in &issue.dependencies {
            let relation = match dependency.kind.as_str() {
                "blocks" => "Blocked by",
                "parent-child" => "Parent",
                _ => "Related",
            };
            if let Some(other) = snapshot.get(&dependency.depends_on_id) {
                list.push(link(relation, other));
            }
        }
        for (source, kind) in snapshot.dependents(id) {
            let relation = match kind.as_str() {
                "blocks" => "Blocks",
                "parent-child" => "Subtask",
                _ => "Related",
            };
            if let Some(other) = snapshot.get(source) {
                list.push(link(relation, other));
            }
        }
        if let Some(label) = Snapshot::sprint_label(issue) {
            let name = label.trim_start_matches("sprint-");
            list.push(Entry::new(
                "Related",
                format!("Open sprint {name}"),
                "flag",
                Action::Browse(project.path.clone(), Some(label.to_string())),
            ));
        }
        list
    }

    /// The values of one property, for the selected tasks.
    fn palette_values(&self, group: Group) -> Vec<Entry> {
        let state = self.ivars().state.borrow();
        let Some(snapshot) = state.snapshot() else {
            return Vec::new();
        };
        let one = match state.picked.as_slice() {
            [id] => snapshot.get(id),
            _ => None,
        };
        if group == Group::Labels {
            let picked: Vec<&Issue> = state
                .picked
                .iter()
                .filter_map(|i| snapshot.get(i))
                .collect();
            return Column::Labels
                .values(snapshot)
                .into_iter()
                .map(|label| {
                    let on = picked.iter().all(|i| i.labels.contains(&label));
                    let command = Action::Command(format!("label={label}"));
                    let icon = if on { "checkmark" } else { "number" };
                    Entry::new("Change labels", label, icon, command)
                })
                .collect();
        }
        if group == Group::Assignee {
            let mut names = Column::Assignee.values(snapshot);
            names.push(String::new());
            return names
                .into_iter()
                .map(|name| {
                    let title = if name.is_empty() { "Unassigned" } else { &name };
                    let current = one.is_some_and(|i| i.assignee == name);
                    Entry::new(
                        "Assign",
                        title,
                        if current { "checkmark" } else { "person" },
                        Action::Command(format!("assignee={name}")),
                    )
                })
                .collect();
        }
        let list = match group {
            Group::Status => choices::statuses(one.map_or("", |i| &i.status)),
            Group::Priority => choices::priorities(one.map(|i| i.priority)),
            Group::Sprint => {
                let labels: Vec<String> = snapshot.sprints().into_iter().map(|s| s.label).collect();
                let current = one.and_then(Snapshot::sprint_label);
                choices::sprints(&labels, current)
            }
            Group::Type => choices::types(one.map_or("", |i| &i.issue_type)),
            Group::Estimate => {
                choices::estimates(one.and_then(|i| i.estimated_minutes).unwrap_or(0))
            }
            Group::Due => choices::dates("due", ""),
            Group::Defer => choices::dates("defer", ""),
            Group::Assignee | Group::Labels => Vec::new(),
        };
        let name = GROUPS.iter().find(|g| g.0 == group).map_or("", |g| g.1);
        let dated = matches!(group, Group::Due | Group::Defer);
        list.into_iter()
            .filter(|choice| !choice.command.is_empty())
            .map(|choice| {
                let mut entry = Entry::new(
                    name,
                    choice.title,
                    "circle",
                    Action::Command(choice.command),
                );
                // A date shortcut cannot tell whether it is the current one.
                entry.icon = if choice.current && !dated {
                    Some(("checkmark", NSColor::controlAccentColor()))
                } else {
                    choice.icon
                };
                entry
            })
            .collect()
    }

    /// Switches to the project of a task and selects it.
    fn open_in(&self, project: &std::path::Path, id: &str) {
        if !self.show_project(project) {
            return;
        }
        self.rebuild_sidebar();
        self.open_issue(id);
    }

    fn show_project(&self, project: &std::path::Path) -> bool {
        let mut state = self.ivars().state.borrow_mut();
        let Some(index) = state.projects.iter().position(|p| p.path == project) else {
            return false;
        };
        if state.project != index {
            state.project = index;
            state.sprint = None;
            state.clear_filters();
            state.selected = None;
            state.picked.clear();
        }
        true
    }

    fn palette_run(&self, action: Action) {
        self.ui().window.makeKeyAndOrderFront(None);
        match action {
            Action::Command(command) => {
                let picked = self.ivars().state.borrow().picked.clone();
                self.perform(&command, &picked);
            }
            // Straight to the changes of tasks: a text field with the focus has
            // an undo of its own.
            Action::Send(action) if action == sel!(undo:) => self.undo_manager().undo(),
            Action::Send(action) if action == sel!(redo:) => self.undo_manager().redo(),
            Action::Send(action) => {
                let app = NSApplication::sharedApplication(self.mtm());
                unsafe { app.sendAction_to_from(action, Some(self), None) };
            }
            Action::Comment => self.write_comment(),
            Action::Appearance(appearance) => self.change_settings(|s| s.appearance = appearance),
            Action::RowHeight(rows) => self.change_settings(|s| s.rows = rows),
            Action::Filter(command) => self.filter_command(&command),
            Action::Narrow(text) => self.narrow(&text),
            Action::New(kind) => self.compose(kind),
            Action::Open(project, id) => self.open_in(&project, &id),
            Action::Browse(project, sprint) => {
                if self.show_project(&project) {
                    self.browse(sprint);
                }
            }
            Action::Copy(format) => {
                let picked = self.ivars().state.borrow().picked.clone();
                self.copy_issues(&picked, format);
            }
            Action::CopyListed => {
                let listed: Vec<String> = {
                    let state = self.ivars().state.borrow();
                    (0..state.rows.len())
                        .filter_map(|row| state.issue_at(row).map(|i| i.id.clone()))
                        .collect()
                };
                self.copy_issues(&listed, Format::Markdown);
            }
            Action::CopyPath => {
                if let Some(path) = self.current_project() {
                    let board = NSPasteboard::generalPasteboard();
                    board.clearContents();
                    board.setString_forType(
                        &NSString::from_str(&path.display().to_string()),
                        unsafe { NSPasteboardTypeString },
                    );
                }
            }
            Action::SelectAll => {
                self.focus_table();
                unsafe { self.ui().table.selectAll(None) };
            }
            Action::Sort(column) => {
                let table = &self.ui().table;
                let descriptor = column
                    .and_then(|id| table.tableColumnWithIdentifier(&NSString::from_str(&id)))
                    .and_then(|c| c.sortDescriptorPrototype());
                // A second time turns the order round, like a click on the header.
                let current = table.sortDescriptors().firstObject();
                let descriptor = descriptor.map(|new| match current {
                    Some(old) if old.key() == new.key() => old
                        .reversedSortDescriptor()
                        .downcast::<NSSortDescriptor>()
                        .unwrap_or(new),
                    _ => new,
                });
                let list: Vec<&NSSortDescriptor> = descriptor.iter().map(|d| &**d).collect();
                table.setSortDescriptors(&NSArray::from_slice(&list));
            }
            Action::ToggleColumn(id) => {
                let item = widgets::menu_item("", sel!(toggleColumn:), &id, self);
                self.toggle_column_of(&item);
            }
            Action::Page(_) => {}
        }
    }

    /// Settings that can be changed without opening their window.
    fn change_settings(&self, change: impl FnOnce(&mut super::settings::Settings)) {
        let mut settings = self.settings();
        change(&mut settings);
        settings.save();
        self.sync_settings();
        self.apply_settings();
    }

    /// Runs every command on the demo projects and reports those that leave
    /// no trace. Left out are the ones that ask, leave the app or only write
    /// to the clipboard, and the values a task already has.
    #[cfg(debug_assertions)]
    pub(super) fn check_commands(&self, id: &str) {
        let app = NSApplication::sharedApplication(self.mtm());
        let project = self.current_project().expect("a project");
        let start = |overview: bool| {
            self.close_form();
            self.close_guide();
            for window in app.windows().iter() {
                if !std::ptr::eq(&*window, &*self.ui().window) {
                    window.orderOut(None);
                }
            }
            self.set_filter(Filter::All);
            self.open_in(&project, id);
            if overview {
                self.show_overview();
                self.pick_in_overview(id);
            }
            self.focus_table();
        };
        let traces = || {
            let state = self.ivars().state.borrow();
            let focus = self.ui().window.firstResponder();
            let windows = app.windows();
            let shown: Vec<usize> = windows
                .iter()
                .filter(|w| w.isVisible())
                .map(|w| Retained::as_ptr(&w) as usize)
                .collect();
            let columns = self.ui().table.tableColumns();
            let hidden: Vec<bool> = columns.iter().map(|c| c.isHidden()).collect();
            format!(
                "{:?} {:?} {:?} {:?} {:?} {} {} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
                state.picked,
                state.project,
                state.sprint,
                state.sort,
                state.search,
                state.overview,
                state.rules.len(),
                self.filter(),
                [0, 2].map(|p| self.pane(p).map(|p| p.isCollapsed())),
                focus.map(|f| Retained::as_ptr(&f) as usize),
                (shown, hidden),
                self.settings(),
                state.snapshot().map(|s| &s.issues),
                (
                    self.ivars().pending.get(),
                    self.ivars().guide.borrow().is_some()
                ),
            )
        };
        let mut tried = 0;
        for overview in [false, true] {
            start(overview);
            let titles: Vec<(String, String)> = self
                .palette_entries()
                .into_iter()
                .filter(|e| !matches!(e.group, "Recent" | "Tasks"))
                .filter(|e| e.icon.as_ref().is_none_or(|i| i.0 != "checkmark"))
                .filter(|e| {
                    !matches!(
                        e.action,
                        Action::Page(_) | Action::Copy(_) | Action::CopyListed | Action::CopyPath
                    )
                })
                .map(|e| (e.title, e.detail))
                .collect();
            for (title, detail) in titles {
                let asks = [
                    "Mark as done",
                    "Delete",
                    "Change status: Done",
                    "Add project",
                    "Refresh",
                    "Show project in Finder",
                    "Documentation",
                    "Release notes",
                    "Report a problem",
                    "Set due date: None",
                    "Set estimate: No estimate",
                    "Defer: None",
                    // The same day as "Defer until tomorrow".
                    "Defer: Tomorrow",
                ];
                if asks.iter().any(|a| title.starts_with(a)) || title.ends_with("Pick a date…") {
                    continue;
                }
                start(overview);
                let entry = self
                    .palette_entries()
                    .into_iter()
                    .find(|e| e.title == title && e.detail == detail);
                // An earlier command may have used it up, like Undo.
                let Some(entry) = entry else { continue };
                let before = traces();
                self.palette_run(entry.action);
                tried += 1;
                if traces() == before {
                    eprintln!("FAIL: “{title}” does nothing (overview: {overview})");
                }
            }
        }
        start(false);
        eprintln!("ok: {tried} commands were run");
    }
}
