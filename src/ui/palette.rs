//! The command palette (⌘K): one field that reaches every task of every
//! project and every action, from the keyboard.

use super::actions::{FORMATS, Format};
use super::{Controller, choices, widgets, with_controller};
use crate::filter::Column;
use crate::model::{Filter, Issue, Snapshot};
use crate::search;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 440.0;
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
}

const GROUPS: [(Group, &str, &str); 8] = [
    (Group::Status, "Change status", "circle.lefthalf.filled"),
    (Group::Priority, "Set priority", "chevron.up.2"),
    (Group::Sprint, "Move to sprint", "flag"),
    (Group::Type, "Change type", "tag"),
    (Group::Assignee, "Assign", "person"),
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
    field: Retained<NSTextField>,
    table: Retained<NSTableView>,
}

#[derive(Default)]
pub struct Ivars {
    views: OnceCell<Views>,
    content: RefCell<Content>,
    /// Opened with Find: narrowing the list is the first choice.
    finding: Cell<bool>,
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
            matches!(
                self.ivars().content.borrow().lines.get(row as usize),
                Some(Line::Item(_))
            )
        }
    }

    impl Palette {
        #[unsafe(method(clicked:))]
        fn clicked(&self, _: Option<&AnyObject>) {
            let row = self.views().table.clickedRow();
            if row >= 0 {
                self.activate();
            }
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
        panel.setAnimationBehavior(NSWindowAnimationBehavior::UtilityWindow);
        panel.setDelegate(Some(ProtocolObject::from_ref(self)));

        let background = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
        background.setMaterial(NSVisualEffectMaterial::Popover);
        background.setState(NSVisualEffectState::Active);

        let glass = NSImageView::new(mtm);
        glass.setImage(widgets::symbol("magnifyingglass").as_deref());
        glass.setContentTintColor(Some(&NSColor::secondaryLabelColor()));

        let field = NSTextField::textFieldWithString(ns_string!(""), mtm);
        field.setBordered(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&NSFont::systemFontOfSize(20.0)));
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
            background.addSubview(part);
        }
        widgets::pin(&[
            glass
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&background.leadingAnchor(), 18.0),
            glass.widthAnchor().constraintEqualToConstant(18.0),
            glass
                .centerYAnchor()
                .constraintEqualToAnchor(&field.centerYAnchor()),
            field
                .topAnchor()
                .constraintEqualToAnchor_constant(&background.topAnchor(), 14.0),
            field
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&glass.trailingAnchor(), 10.0),
            field
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&background.trailingAnchor(), -18.0),
            line.topAnchor()
                .constraintEqualToAnchor_constant(&field.bottomAnchor(), 12.0),
            line.leadingAnchor()
                .constraintEqualToAnchor(&background.leadingAnchor()),
            line.trailingAnchor()
                .constraintEqualToAnchor(&background.trailingAnchor()),
            scroll
                .topAnchor()
                .constraintEqualToAnchor(&line.bottomAnchor()),
            scroll
                .leadingAnchor()
                .constraintEqualToAnchor(&background.leadingAnchor()),
            scroll
                .trailingAnchor()
                .constraintEqualToAnchor(&background.trailingAnchor()),
            scroll
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&hint.topAnchor(), -8.0),
            hint.leadingAnchor()
                .constraintEqualToAnchor_constant(&background.leadingAnchor(), 18.0),
            hint.bottomAnchor()
                .constraintEqualToAnchor_constant(&background.bottomAnchor(), -10.0),
        ]);
        panel.setContentView(Some(&background));
        let views = Views {
            panel,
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
    pub fn window(&self) -> &NSWindow {
        &self.views().panel
    }

    /// Opens over `parent`, or closes when already open.
    /// `find` starts with a text to narrow the list to, `None` with any search.
    pub fn toggle(&self, controller: &Controller, parent: &NSWindow, find: Option<&str>) {
        let views = self.views();
        if views.panel.isVisible() {
            self.close();
            return;
        }
        self.ivars().finding.set(find.is_some());
        self.reset(controller.palette_entries(), None);
        if let Some(text) = find.filter(|t| !t.is_empty()) {
            views.field.setStringValue(&NSString::from_str(text));
            self.refresh();
        }
        let frame = parent.frame();
        views.panel.setFrameTopLeftPoint(NSPoint::new(
            frame.origin.x + (frame.size.width - WIDTH) / 2.0,
            frame.origin.y + frame.size.height - 110.0,
        ));
        views.panel.makeKeyAndOrderFront(None);
        views.panel.makeFirstResponder(Some(&views.field));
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
            entries.retain(|e| !matches!(e.action, Action::Narrow(_)));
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
                if page.is_none() {
                    lines.push(Line::Item(entries.len()));
                }
                lines.extend(
                    search::rank(&query, texts.iter().map(String::as_str), LIMIT)
                        .into_iter()
                        .map(Line::Item),
                );
                if page.is_none() {
                    entries.push(Entry::new(
                        "",
                        format!("Show only tasks with “{typed}”"),
                        "line.3.horizontal.decrease",
                        Action::Narrow(typed.to_string()),
                    ));
                }
            }
        }
        self.views().table.reloadData();
        // The first line narrows the list; a plain search starts at its best match.
        let results = self.ivars().content.borrow().lines.len();
        let skip = !query.trim().is_empty() && !self.ivars().finding.get();
        let on_page = self.ivars().content.borrow().page.is_some();
        self.select_from(isize::from(skip && !on_page && results > 1), 1);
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
        with_controller(|c| self.reset(c.palette_entries(), None));
        true
    }

    /// Tab on a task opens it and offers what can be done with it.
    fn drill(&self) {
        match self.selected() {
            Some(Action::Open(project, id)) => with_controller(|c| {
                c.open_in(&project, &id);
                self.reset(c.palette_entries(), None);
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

impl Controller {
    pub(super) fn show_palette(&self) {
        let palette = self.palette();
        palette.toggle(self, &self.ui().window, None);
    }

    /// The same window, ready to narrow the list.
    pub(super) fn find(&self) {
        // There is no list to narrow; the palette searches every project.
        if self.on_overview() {
            return self.show_palette();
        }
        let text = self.ivars().state.borrow().search.clone();
        self.palette().toggle(self, &self.ui().window, Some(&text));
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
                for (title, icon, action) in [
                    ("Edit title", "pencil", sel!(renameTask:)),
                    ("Edit description", "doc.text", sel!(editDescription:)),
                ] {
                    list.push(
                        Entry::new(group, title, icon, Action::Send(action)).detail(what.clone()),
                    );
                }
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
        list.push(Entry::new(go, "New task", "plus", Action::New("task")).detail("⌘N"));
        list.push(Entry::new(
            go,
            "New sprint",
            "flag.badge.ellipsis",
            Action::New("sprint"),
        ));
        // Filters, sorting and columns belong to the list of a project.
        let overview = self.on_overview();
        for filter in Filter::ALL.into_iter().filter(|_| !overview) {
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
        for (title, keys, icon, action) in [
            ("Overview", "⌘1", "square.grid.2x2", sel!(showOverview:)),
            (
                "Toggle sidebar",
                "⌃⌘S",
                "sidebar.left",
                sel!(switchSidebar:),
            ),
            (
                "Toggle details",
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
        ] {
            list.push(Entry::new(go, title, icon, Action::Send(action)).detail(keys));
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
            Group::Assignee => Vec::new(),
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
            Action::Send(selector) => {
                let app = NSApplication::sharedApplication(self.mtm());
                unsafe { app.sendAction_to_from(selector, None, None) };
            }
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
            Action::SelectAll => unsafe { self.ui().table.selectAll(None) },
            Action::Sort(column) => {
                let table = &self.ui().table;
                let descriptor = column
                    .and_then(|id| table.tableColumnWithIdentifier(&NSString::from_str(&id)))
                    .and_then(|c| c.sortDescriptorPrototype());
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
}
