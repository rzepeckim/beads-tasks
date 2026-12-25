//! Window controller: owns the state and feeds the AppKit views.

mod actions;
mod choices;
mod compose;
mod crumbs;
mod detail;
mod dialogs;
mod editing;
mod filters;
mod guide;
mod header;
mod history;
mod overview;
mod palette;
mod row;
mod settings;
#[cfg(debug_assertions)]
mod snapshot;
mod table;
mod tips;
mod title;
mod views;
mod widgets;

use crate::edit::Text;
use crate::filter::{self, Rule};
use crate::journal::{self, Entry};
use crate::model::{Filter, Issue, Row, Snapshot, Sprint, SprintState};
use crate::nav::Trail;
use crate::{bd, time};
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::NSBundle;
use objc2_foundation::*;
use settings::{DETAILS_AUTO, HIDDEN_KEY, OPEN_WITH, Settings, SettingsWindow};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use widgets::symbol;

const PROJECTS_KEY: &str = "projects";
/// Position of the details panel in the split view.
const DETAILS: usize = 2;
const LOG_FILE: &str = "activity.jsonl";
const SEARCH_ITEM: &str = "search";
const REFRESH_ITEM: &str = "refresh";
const NEW_ITEM: &str = "new";
const HISTORY_ITEM: &str = "history";
const PATH_ITEM: &str = "path";
const NAV_ITEM: &str = "navigate";
/// Where the previous version of the app kept its settings.
const BUNDLE_ID: &str = "io.github.rzepeckim.beads-tasks";
const OLD_DOMAIN: &str = "local.beads-viewer";
const HELP_URL: &str = "https://rzepeckim.github.io/beads-tasks/guide.html";
const RELEASES_URL: &str = "https://rzepeckim.github.io/beads-tasks/releases.html";
const ISSUES_URL: &str = "https://github.com/rzepeckim/beads-tasks/issues";

struct Project {
    path: PathBuf,
    snapshot: Option<Snapshot>,
    error: Option<String>,
    stamp: Option<SystemTime>,
    loading: bool,
    /// Asked to reload while a load was running.
    again: bool,
}

impl Project {
    fn new(path: PathBuf) -> Self {
        Project {
            path,
            snapshot: None,
            error: None,
            stamp: None,
            loading: false,
            again: false,
        }
    }

    fn name(&self) -> String {
        folder_name(&self.path)
    }

    /// Where the project is and what the number next to it counts.
    fn tip(&self) -> String {
        let path = self.path.to_string_lossy();
        match (&self.error, &self.snapshot) {
            (Some(error), _) => format!("{path}\n{error}"),
            (None, Some(snapshot)) => format!("{path}\n{} unfinished", snapshot.unfinished()),
            (None, None) => path.into_owned(),
        }
    }
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Where the activity log lives. `BEADS_SUPPORT_DIR` overrides it in tests.
fn support_dir() -> PathBuf {
    std::env::var_os("BEADS_SUPPORT_DIR").map_or_else(
        || {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join("Library/Application Support/Beads Tasks")
        },
        PathBuf::from,
    )
}

/// Sidebar rows. The outline view does not retain its items, so the strings
/// are kept alive next to the nodes they stand for.
struct Node {
    key: Retained<NSString>,
    project: usize,
    sprint: Option<String>,
    title: String,
    /// Symbol of a sprint row.
    icon: &'static str,
    tip: String,
    children: Vec<Node>,
}

#[derive(Default)]
struct State {
    projects: Vec<Project>,
    tree: Vec<Node>,
    header: Option<Retained<NSString>>,
    /// The first sidebar row, above the projects.
    home: Option<Retained<NSString>>,
    /// The start page is shown instead of the current project.
    overview: bool,
    project: usize,
    sprint: Option<String>,
    search: String,
    rows: Vec<Row>,
    /// The single selected task, shown in the inspector.
    selected: Option<String>,
    /// Every selected task.
    picked: Vec<String>,
    /// Tasks the context menu acts on.
    targets: Vec<String>,
    sort: Option<(String, bool)>,
    /// Text section open in the editor, with its task.
    editing: Option<(String, Text)>,
    fields: detail::Fields,
    /// What the inspector currently displays: tasks and their content.
    drawn: (Vec<String>, String),
    /// The next redraw follows an action of the user.
    force: bool,
    /// Task to select after the next load.
    reveal: Option<String>,
    /// Column filters on top of the segment and the search.
    rules: Vec<Rule>,
    /// What the filter bar currently shows, to rebuild it only on change.
    rules_drawn: Option<String>,
    trail: Trail,
}

impl State {
    fn issue_at(&self, row: usize) -> Option<&Issue> {
        match self.rows.get(row)? {
            Row::Issue(i) => self.snapshot().map(|s| &s.issues[*i]),
            Row::Section(..) => None,
        }
    }

    fn clear_filters(&mut self) {
        self.rules.clear();
        self.search.clear();
    }

    fn snapshot(&self) -> Option<&Snapshot> {
        self.projects.get(self.project)?.snapshot.as_ref()
    }

    fn node(&self, key: &NSString) -> Option<&Node> {
        self.tree
            .iter()
            .flat_map(|p| std::iter::once(p).chain(&p.children))
            .find(|n| n.key.isEqualToString(key))
    }

    fn is_home(&self, key: &NSString) -> bool {
        self.home.as_ref().is_some_and(|h| h.isEqualToString(key))
    }

    /// Top level of the sidebar.
    fn roots(&self) -> Vec<&Retained<NSString>> {
        self.home.iter().chain(&self.header).collect()
    }
}

struct Ui {
    window: Retained<NSWindow>,
    outline: Retained<NSOutlineView>,
    overview: Retained<overview::Overview>,
    /// The page of a project: tiles, filters and the task table.
    list: Retained<NSView>,
    notice: Retained<NSTextField>,
    bar: Retained<header::Bar>,
    tiles: Retained<NSStackView>,
    table: Retained<NSTableView>,
    empty: Retained<NSTextField>,
    inspector: Retained<NSScrollView>,
    document: Retained<views::Flipped>,
    /// Opens the palette, the one place to search and to run commands.
    search: Retained<NSButton>,
    path: Retained<NSPathControl>,
    rules: Retained<NSStackView>,
    nav: Retained<NSSegmentedControl>,
}

#[derive(Default)]
struct Ivars {
    state: RefCell<State>,
    ui: OnceCell<Ui>,
    filter: Cell<usize>,
    /// Set while views are reloaded, to ignore the resulting notifications.
    reloading: Cell<bool>,
    settings: Cell<Option<Settings>>,
    preferences: OnceCell<SettingsWindow>,
    /// Minute of the last redraw, so running times stay current.
    minute: Cell<i64>,
    undo: OnceCell<Retained<NSUndoManager>>,
    text_undo: OnceCell<Retained<NSUndoManager>>,
    history: RefCell<Vec<editing::Step>>,
    /// Writes not yet finished; loads started before then are stale.
    pending: Cell<usize>,
    writer: OnceCell<dispatch2::DispatchRetained<DispatchQueue>>,
    activity: OnceCell<Retained<history::History>>,
    palette: OnceCell<Retained<palette::Palette>>,
    guide: RefCell<Option<Retained<NSPopover>>>,
    page: Cell<usize>,
    form: RefCell<Option<std::rc::Rc<compose::Form>>>,
    /// Whether something was selected when the details panel was last arranged.
    detailed: Cell<bool>,
    #[cfg(debug_assertions)]
    staged: Cell<bool>,
}

/// Runs on the main thread, where the controller lives.
fn with_controller(run: impl FnOnce(&Controller)) {
    CONTROLLER.with(|c| {
        if let Some(controller) = c.get() {
            run(controller);
        }
    });
}

thread_local! {
    static CONTROLLER: OnceCell<Retained<Controller>> = const { OnceCell::new() };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Controller has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSApplicationDelegate for Controller {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _: &NSNotification) {
            self.build_window();
            self.migrate_defaults();
            bd::set_binary(settings::chosen_bd());
            self.restore_projects();
            #[cfg(debug_assertions)]
            snapshot::schedule(self);
            self.show_guide_once();
            unsafe {
                NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                    4.0,
                    self,
                    sel!(pollChanges:),
                    None,
                    true,
                )
            };
        }

        #[unsafe(method(applicationDidBecomeActive:))]
        fn did_become_active(&self, _: &NSNotification) {
            self.reload_changed();
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_reopen(&self, _: &NSApplication, _visible: bool) -> bool {
            self.show_window();
            true
        }
    }

    unsafe impl NSOutlineViewDataSource for Controller {
        #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
        fn number_of_children(&self, _: &NSOutlineView, item: Option<&AnyObject>) -> NSInteger {
            let state = self.ivars().state.borrow();
            let count = match item.and_then(|i| i.downcast_ref::<NSString>()) {
                // The outline asks before the first sidebar build.
                None => state.roots().len(),
                Some(key) if state.is_home(key) => 0,
                Some(key) => match state.node(key) {
                    Some(node) => node.children.len(),
                    None => state.tree.len(),
                },
            };
            count as NSInteger
        }

        #[unsafe(method_id(outlineView:child:ofItem:))]
        fn child(&self, _: &NSOutlineView, index: NSInteger, item: Option<&AnyObject>) -> Retained<AnyObject> {
            let state = self.ivars().state.borrow();
            let key = match item.and_then(|i| i.downcast_ref::<NSString>()) {
                None => state.roots()[index as usize].clone(),
                Some(key) => match state.node(key) {
                    Some(node) => node.children[index as usize].key.clone(),
                    None => state.tree[index as usize].key.clone(),
                },
            };
            key.into_super().into_super()
        }

        #[unsafe(method(outlineView:isItemExpandable:))]
        fn is_expandable(&self, _: &NSOutlineView, item: &AnyObject) -> bool {
            let state = self.ivars().state.borrow();
            item.downcast_ref::<NSString>()
                .is_some_and(|key| {
                    !state.is_home(key) && state.node(key).is_none_or(|n| !n.children.is_empty())
                })
        }
    }

    unsafe impl NSControlTextEditingDelegate for Controller {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, notification: &NSNotification) {
            let control = notification.object().and_then(|o| o.downcast::<NSControl>().ok());
            if let Some(control) = control {
                self.filter_typed(&control);
            }
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn text_ended(&self, notification: &NSNotification) {
            let control = notification.object().and_then(|o| o.downcast::<NSControl>().ok());
            if let Some(control) = control {
                self.field_edited(&control);
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn text_command(&self, control: &NSControl, _: &NSTextView, command: Sel) -> bool {
            let key = control.identifier().map(|i| i.to_string()).unwrap_or_default();
            if command == sel!(cancelOperation:) {
                // Escape drops the typing and keeps the stored value.
                control.abortEditing();
                self.focus_table();
                self.redraw_soon();
                return true.into();
            }
            if command == sel!(insertNewline:) {
                if key == "comment" {
                    self.send_comment();
                } else {
                    self.focus_table();
                }
                return true.into();
            }
            false
        }
    }

    unsafe impl NSTextFieldDelegate for Controller {}

    unsafe impl NSTokenFieldDelegate for Controller {}

    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method_id(windowWillReturnUndoManager:))]
        fn window_undo(&self, _: &NSWindow) -> Option<Retained<NSUndoManager>> {
            Some(self.undo_manager())
        }
    }

    impl Controller {
        #[unsafe(method(outlineView:validateDrop:proposedItem:proposedChildIndex:))]
        fn validate_drop(
            &self,
            outline: &NSOutlineView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            _: Option<&AnyObject>,
            _: NSInteger,
        ) -> NSDragOperation {
            if dropped_projects(info).is_empty() {
                return NSDragOperation::None;
            }
            // The whole list is the target, not a row in it.
            unsafe { outline.setDropItem_dropChildIndex(None, -1) };
            NSDragOperation::Copy
        }

        #[unsafe(method(outlineView:acceptDrop:item:childIndex:))]
        fn accept_drop(
            &self,
            _: &NSOutlineView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            _: Option<&AnyObject>,
            _: NSInteger,
        ) -> bool {
            let paths = dropped_projects(info);
            let added = !paths.is_empty();
            for path in paths {
                self.add_project(path);
            }
            self.rebuild_sidebar();
            self.show_issues();
            added
        }

        /// Dragging rows out drops their ids and titles as text.
        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn drag_row(&self, _: &NSTableView, row: NSInteger) -> Option<Retained<NSString>> {
            let state = self.ivars().state.borrow();
            state
                .issue_at(row as usize)
                .map(|i| NSString::from_str(&format!("{} {}", i.id, i.title)))
        }
    }

    unsafe impl NSOutlineViewDelegate for Controller {
        #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
        fn outline_cell(
            &self,
            _: &NSOutlineView,
            _: Option<&NSTableColumn>,
            item: &AnyObject,
        ) -> Option<Retained<NSView>> {
            item.downcast_ref::<NSString>().map(|key| self.sidebar_cell(key))
        }

        #[unsafe(method(outlineView:isGroupItem:))]
        fn is_group(&self, _: &NSOutlineView, item: &AnyObject) -> bool {
            let state = self.ivars().state.borrow();
            item.downcast_ref::<NSString>()
                .is_some_and(|key| !state.is_home(key) && state.node(key).is_none())
        }

        #[unsafe(method(outlineView:shouldSelectItem:))]
        fn should_select(&self, _: &NSOutlineView, item: &AnyObject) -> bool {
            let state = self.ivars().state.borrow();
            item.downcast_ref::<NSString>()
                .is_some_and(|key| state.is_home(key) || state.node(key).is_some())
        }

        #[unsafe(method(outlineViewSelectionDidChange:))]
        fn sidebar_selection(&self, _: &NSNotification) {
            if self.ivars().reloading.get() {
                return;
            }
            let ui = self.ui();
            let Some(key) = ui
                .outline
                .itemAtRow(ui.outline.selectedRow())
                .and_then(|i| i.downcast::<NSString>().ok())
            else {
                return;
            };
            if self.ivars().state.borrow().is_home(&key) {
                return self.show_overview();
            }
            {
                let mut state = self.ivars().state.borrow_mut();
                let Some((project, sprint)) = state.node(&key).map(|n| (n.project, n.sprint.clone())) else {
                    return;
                };
                state.overview = false;
                state.project = project;
                state.sprint = sprint;
                state.selected = None;
                state.picked.clear();
            }
            self.open_selection();
        }
    }

    unsafe impl NSTableViewDataSource for Controller {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _: &NSTableView) -> NSInteger {
            self.ivars().state.borrow().rows.len() as NSInteger
        }

        #[unsafe(method(tableView:sortDescriptorsDidChange:))]
        fn sort_changed(&self, table: &NSTableView, _: &NSArray<NSSortDescriptor>) {
            let sort = table
                .sortDescriptors()
                .firstObject()
                .and_then(|d| d.key().map(|k| (k.to_string(), d.ascending())));
            self.ivars().state.borrow_mut().sort = sort;
            self.show_issues();
        }
    }

    unsafe impl NSTableViewDelegate for Controller {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn table_cell(
            &self,
            table: &NSTableView,
            column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            match column {
                Some(column) => self.issue_cell(table, &column.identifier(), row as usize),
                None => self.section_cell(row as usize),
            }
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, _: &NSTableView, row: NSInteger) -> Option<Retained<NSTableRowView>> {
            self.active_row(row as usize)
        }

        #[unsafe(method(tableView:isGroupRow:))]
        fn is_section(&self, _: &NSTableView, row: NSInteger) -> bool {
            matches!(self.ivars().state.borrow().rows.get(row as usize), Some(Row::Section(..)))
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select_row(&self, _: &NSTableView, row: NSInteger) -> bool {
            matches!(self.ivars().state.borrow().rows.get(row as usize), Some(Row::Issue(_)))
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn table_selection(&self, _: &NSNotification) {
            if self.ivars().reloading.get() {
                return;
            }
            let picked = self.table_selection_ids();
            {
                let mut state = self.ivars().state.borrow_mut();
                state.selected = match picked.as_slice() {
                    [id] => Some(id.clone()),
                    _ => None,
                };
                state.picked = picked;
            }
            self.show_detail();
        }
    }

    unsafe impl NSMenuDelegate for Controller {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            let header = self.ui().table.headerView().and_then(|h| h.menu());
            if header.is_some_and(|h| std::ptr::eq(&*h, menu)) {
                self.fill_header_menu(menu);
            } else {
                self.fill_context_menu(menu);
            }
        }
    }

    unsafe impl NSTextViewDelegate for Controller {
        #[unsafe(method_id(undoManagerForTextView:))]
        fn editor_undo(&self, _: &NSTextView) -> Option<Retained<NSUndoManager>> {
            Some(self.text_undo_manager())
        }
    }

    unsafe impl NSTextDelegate for Controller {}

    unsafe impl NSToolbarDelegate for Controller {
        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default_items(&self, _: &NSToolbar) -> Retained<NSArray<NSString>> {
            toolbar_items()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed_items(&self, _: &NSToolbar) -> Retained<NSArray<NSString>> {
            toolbar_items()
        }

        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn toolbar_item(&self, _: &NSToolbar, identifier: &NSString, _: bool) -> Option<Retained<NSToolbarItem>> {
            self.make_toolbar_item(identifier)
        }
    }

    impl Controller {
        #[unsafe(method(addProject:))]
        fn add_project_action(&self, _: Option<&AnyObject>) {
            self.pick_folder();
        }

        #[unsafe(method(removeProject:))]
        fn remove_project_action(&self, _: Option<&AnyObject>) {
            self.remove_clicked_project();
        }

        #[unsafe(method(revealProject:))]
        fn reveal_project_action(&self, _: Option<&AnyObject>) {
            if let Some(index) = self.clicked_project() {
                self.reveal(index);
            }
        }

        #[unsafe(method(refresh:))]
        fn refresh_action(&self, _: Option<&AnyObject>) {
            let count = self.ivars().state.borrow().projects.len();
            (0..count).for_each(|i| self.load(i));
        }

        #[unsafe(method(pollChanges:))]
        fn poll_changes(&self, _: &NSTimer) {
            self.reload_changed();
            self.tick();
        }

        #[unsafe(method(showSettings:))]
        fn show_settings_action(&self, _: Option<&AnyObject>) {
            self.show_settings();
        }

        #[unsafe(method(settingsChanged:))]
        fn settings_changed(&self, _: Option<&AnyObject>) {
            if let Some(preferences) = self.ivars().preferences.get() {
                let details = self.settings().details;
                self.ivars().settings.set(Some(preferences.commit()));
                self.apply_settings();
                if self.settings().details != details {
                    self.apply_details_setting();
                }
            }
        }

        #[unsafe(method(settingsColumn:))]
        fn settings_column(&self, sender: &NSButton) {
            if let Some(id) = sender.identifier() {
                self.hide_column(&id, sender.state() != NSControlStateValueOn);
            }
        }

        #[unsafe(method(restoreSettings:))]
        fn restore_settings(&self, _: Option<&AnyObject>) {
            Settings::forget();
            self.apply_hidden_columns();
            self.bd_changed();
            self.apply_details_setting();
        }

        #[unsafe(method(chooseBd:))]
        fn choose_bd_action(&self, _: Option<&AnyObject>) {
            self.pick_bd();
        }

        #[unsafe(method(automaticBd:))]
        fn automatic_bd(&self, _: Option<&AnyObject>) {
            settings::choose_bd(None);
            self.bd_changed();
        }

        #[unsafe(method(revealLog:))]
        fn reveal_log(&self, _: Option<&AnyObject>) {
            let folder = support_dir();
            let log = folder.join(LOG_FILE);
            // Nothing is written before the first edit, so there may be no file yet.
            let _ = std::fs::create_dir_all(&folder);
            show_in_finder(if log.exists() { &log } else { &folder });
        }

        #[unsafe(method(openHelp:))]
        fn open_help(&self, _: Option<&AnyObject>) {
            open_page(HELP_URL);
        }

        #[unsafe(method(openReleaseNotes:))]
        fn open_release_notes(&self, _: Option<&AnyObject>) {
            open_page(RELEASES_URL);
        }

        #[unsafe(method(reportProblem:))]
        fn report_problem(&self, _: Option<&AnyObject>) {
            open_page(ISSUES_URL);
        }

        #[cfg(debug_assertions)]
        #[unsafe(method(writeSnapshot:))]
        fn write_snapshot(&self, _: &NSTimer) {
            snapshot::write(self);
        }

        #[unsafe(method(showOverview:))]
        fn show_overview_action(&self, _: Option<&AnyObject>) {
            self.show_window();
            self.show_overview();
            self.focus_table();
        }

        /// Return on the start page.
        #[unsafe(method(openLine:))]
        fn open_line_action(&self, _: Option<&AnyObject>) {
            self.open_selected_line();
        }

        #[unsafe(method(focusSearch:))]
        fn focus_search(&self, _: Option<&AnyObject>) {
            self.find();
        }

        /// Reached through the responder chain when the table has the focus.
        #[unsafe(method(copy:))]
        fn copy_rows(&self, _: Option<&AnyObject>) {
            let picked = self.ivars().state.borrow().picked.clone();
            self.copy_issues(&picked, actions::Format::Line);
        }

        #[unsafe(method(copyTargets:))]
        fn copy_targets(&self, sender: &NSMenuItem) {
            self.copy_menu_item(sender.tag());
        }

        #[unsafe(method(showTargetSprint:))]
        fn show_target_sprint_action(&self, _: Option<&AnyObject>) {
            self.show_target_sprint();
        }

        #[unsafe(method(revealCurrent:))]
        fn reveal_current(&self, _: Option<&AnyObject>) {
            let project = self.ivars().state.borrow().project;
            self.reveal(project);
        }

        #[unsafe(method(copyProjectPath:))]
        fn copy_project_path(&self, _: Option<&AnyObject>) {
            let Some(index) = self.clicked_project() else {
                return;
            };
            let path = self.ivars().state.borrow().projects[index].path.clone();
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            board.setString_forType(&NSString::from_str(&path.to_string_lossy()), unsafe {
                NSPasteboardTypeString
            });
        }

        #[unsafe(method(copyIssueId:))]
        fn copy_issue_id(&self, _: Option<&AnyObject>) {
            let picked = self.ivars().state.borrow().picked.clone();
            self.copy_issues(&picked, actions::Format::Id);
        }

        #[unsafe(method(run:))]
        fn run_command(&self, sender: &NSControl) {
            if let Some(command) = sender.identifier().map(|i| i.to_string()) {
                let ids = self.picked();
                self.perform(&command, &ids);
            }
        }

        #[unsafe(method(applyToShown:))]
        fn apply_to_shown(&self, sender: &NSMenuItem) {
            let ids = self.picked();
            self.apply_menu_item(sender, &ids);
        }

        #[unsafe(method(applyToTargets:))]
        fn apply_to_targets(&self, sender: &NSMenuItem) {
            let ids = self.ivars().state.borrow().targets.clone();
            self.apply_menu_item(sender, &ids);
        }

        #[unsafe(method(performUndo:))]
        fn perform_undo(&self, number: &NSNumber) {
            self.undo_step(number);
        }

        #[unsafe(method(newTask:))]
        fn new_task_action(&self, _: Option<&AnyObject>) {
            self.compose("task");
        }

        #[unsafe(method(newItem:))]
        fn new_item(&self, sender: &NSMenuItem) {
            let kind = sender.representedObject().and_then(|o| o.downcast::<NSString>().ok());
            if let Some(kind) = kind {
                self.compose(&kind.to_string());
            }
        }

        #[unsafe(method(formCreate:))]
        fn form_create_action(&self, _: Option<&AnyObject>) {
            self.form_create();
        }

        #[unsafe(method(formCancel:))]
        fn form_cancel_action(&self, _: Option<&AnyObject>) {
            self.close_form();
        }

        #[unsafe(method(formMore:))]
        fn form_more_action(&self, _: Option<&AnyObject>) {
            self.form_more();
        }

        #[unsafe(method(formSprintChanged:))]
        fn form_sprint_action(&self, _: Option<&AnyObject>) {
            self.form_sprint_changed();
        }

        #[unsafe(method(renameTask:))]
        fn rename_action(&self, _: Option<&AnyObject>) {
            self.rename_picked();
        }

        #[unsafe(method(editDescription:))]
        fn edit_description(&self, _: Option<&AnyObject>) {
            let ids = self.picked();
            self.perform("edit=description", &ids);
        }

        #[unsafe(method(closeTasks:))]
        fn close_tasks(&self, _: Option<&AnyObject>) {
            let ids = self.picked();
            if !ids.is_empty() {
                self.perform("status=closed", &ids);
            }
        }

        #[unsafe(method(deleteTasks:))]
        fn delete_tasks(&self, _: Option<&AnyObject>) {
            let ids = self.picked();
            self.perform("delete", &ids);
        }

        #[unsafe(method(chooseStatus:))]
        fn choose_status(&self, _: Option<&AnyObject>) {
            self.popup_at_selection("status");
        }

        #[unsafe(method(choosePriority:))]
        fn choose_priority(&self, _: Option<&AnyObject>) {
            self.popup_at_selection("priority");
        }

        #[unsafe(method(cellClicked:))]
        fn cell_click(&self, _: Option<&AnyObject>) {
            self.cell_clicked();
        }

        #[unsafe(method(filterCommand:))]
        fn filter_menu(&self, sender: &NSMenuItem) {
            let command = sender.representedObject().and_then(|o| o.downcast::<NSString>().ok());
            if let Some(command) = command {
                self.filter_command(&command.to_string());
            }
        }

        #[unsafe(method(addFilter:))]
        fn add_filter(&self, _: Option<&AnyObject>) {
            self.show_window();
            self.add_filter_menu();
        }

        #[unsafe(method(showPalette:))]
        fn show_palette_action(&self, _: Option<&AnyObject>) {
            self.show_palette();
        }

        #[unsafe(method(filterButton:))]
        fn filter_button(&self, sender: &NSControl) {
            if let Some(command) = sender.identifier() {
                self.filter_press(&command.to_string(), sender);
            }
        }

        #[unsafe(method(browseSprint:))]
        fn browse_sprint(&self, sender: &NSMenuItem) {
            let label = sender.representedObject().and_then(|o| o.downcast::<NSString>().ok());
            if let Some(label) = label {
                let label = label.to_string();
                self.browse((!label.is_empty()).then_some(label));
            }
        }

        #[unsafe(method(navigate:))]
        fn navigate(&self, sender: &NSSegmentedControl) {
            self.go(sender.selectedSegment() == 1);
        }

        #[unsafe(method(goBack:))]
        fn go_back(&self, _: Option<&AnyObject>) {
            self.go(false);
        }

        #[unsafe(method(goForward:))]
        fn go_forward(&self, _: Option<&AnyObject>) {
            self.go(true);
        }

        #[unsafe(method(crumbClicked:))]
        fn crumb(&self, _: Option<&AnyObject>) {
            self.crumb_clicked();
        }

        #[unsafe(method(showActivity:))]
        fn show_activity_action(&self, _: Option<&AnyObject>) {
            self.show_activity();
        }

        #[unsafe(method(revealEntry:))]
        fn reveal_entry(&self, row: &NSNumber) {
            self.reveal_change(row.as_usize());
        }

        #[unsafe(method(showGuide:))]
        fn show_guide_action(&self, _: Option<&AnyObject>) {
            self.show_window();
            self.show_guide();
        }

        #[unsafe(method(guideNext:))]
        fn guide_next(&self, _: Option<&AnyObject>) {
            self.guide_page(self.ivars().page.get() + 1);
        }

        #[unsafe(method(guideBack:))]
        fn guide_back(&self, _: Option<&AnyObject>) {
            self.guide_page(self.ivars().page.get().saturating_sub(1));
        }

        #[unsafe(method(guideTry:))]
        fn guide_try_action(&self, _: Option<&AnyObject>) {
            self.guide_try();
        }

        #[unsafe(method(guideSkip:))]
        fn guide_skip(&self, _: Option<&AnyObject>) {
            self.close_guide();
        }

        #[unsafe(method(toggleColumn:))]
        fn toggle_column(&self, sender: &NSMenuItem) {
            self.toggle_column_of(sender);
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, item: &NSMenuItem) -> bool {
            let action = item.action();
            let on_tasks = [
                sel!(renameTask:),
                sel!(editDescription:),
                sel!(closeTasks:),
                sel!(deleteTasks:),
                sel!(chooseStatus:),
                sel!(choosePriority:),
            ];
            for (switch, pane, name) in [
                (sel!(switchSidebar:), 0, "Sidebar"),
                (sel!(switchDetails:), 2, "Details"),
            ] {
                if action == Some(switch) {
                    let hidden = self.pane(pane).is_some_and(|p| p.isCollapsed());
                    let verb = if hidden { "Show" } else { "Hide" };
                    item.setTitle(&NSString::from_str(&format!("{verb} {name}")));
                }
            }
            if action.is_some_and(|a| on_tasks.contains(&a)) {
                return (!self.is_typing() && !self.picked().is_empty()).into();
            }
            if action == Some(sel!(addFilter:)) {
                return (!self.on_overview()).into();
            }
            if action.is_some_and(|a| !self.has_effect(a)) {
                return false.into();
            }
            let on_project = [
                sel!(revealProject:),
                sel!(copyProjectPath:),
                sel!(removeProject:),
            ];
            if action.is_some_and(|a| on_project.contains(&a)) {
                return self.clicked_project().is_some().into();
            }
            true
        }

        #[unsafe(method(switchSidebar:))]
        fn switch_sidebar(&self, _: Option<&AnyObject>) {
            self.switch_pane(0);
        }

        #[unsafe(method(switchDetails:))]
        fn switch_details(&self, _: Option<&AnyObject>) {
            self.switch_pane(2);
        }

        #[unsafe(method(showMainWindow:))]
        fn show_main_window(&self, _: Option<&AnyObject>) {
            self.show_window();
        }
    }
);

/// Opens the browser; the app itself stays offline.
fn open_page(address: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(address)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

fn show_in_finder(path: &Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
}

fn toolbar_items() -> Retained<NSArray<NSString>> {
    unsafe {
        NSArray::from_slice(&[
            NSToolbarToggleSidebarItemIdentifier,
            NSToolbarSidebarTrackingSeparatorItemIdentifier,
            &NSString::from_str(NAV_ITEM),
            NSToolbarFlexibleSpaceItemIdentifier,
            &NSString::from_str(PATH_ITEM),
            NSToolbarFlexibleSpaceItemIdentifier,
            &NSString::from_str(HISTORY_ITEM),
            &NSString::from_str(NEW_ITEM),
            &NSString::from_str(SEARCH_ITEM),
            NSToolbarInspectorTrackingSeparatorItemIdentifier,
            NSToolbarFlexibleSpaceItemIdentifier,
            NSToolbarToggleInspectorItemIdentifier,
        ])
    }
}

fn hidden_columns() -> Vec<String> {
    NSUserDefaults::standardUserDefaults()
        .stringArrayForKey(&NSString::from_str(HIDDEN_KEY))
        .map(|list| list.iter().map(|s| s.to_string()).collect())
        .unwrap_or_default()
}

/// Folders being dragged that hold a beads project.
fn dropped_projects(info: &ProtocolObject<dyn NSDraggingInfo>) -> Vec<PathBuf> {
    let Some(items) = info.draggingPasteboard().pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| item.stringForType(unsafe { NSPasteboardTypeFileURL }))
        .filter_map(|text| NSURL::URLWithString(&text))
        .filter_map(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
        .filter(|path| path.join(".beads").is_dir())
        .collect()
}

impl Controller {
    fn settings(&self) -> Settings {
        if let Some(settings) = self.ivars().settings.get() {
            return settings;
        }
        let settings = Settings::load();
        self.ivars().settings.set(Some(settings));
        settings
    }

    /// Sidebar, list and details, from left to right.
    fn pane(&self, index: usize) -> Option<Retained<NSSplitViewItem>> {
        let split = self.ui().window.contentViewController()?;
        let split = split.downcast::<NSSplitViewController>().ok()?;
        split.splitViewItems().iter().nth(index)
    }

    /// The details panel comes with a selection and goes with it. In between
    /// the user may close or open it, so only a change of the two matters.
    fn arrange_details(&self) {
        let any = !self.ivars().state.borrow().picked.is_empty();
        if self.ivars().detailed.replace(any) == any || self.settings().details != DETAILS_AUTO {
            return;
        }
        if let Some(pane) = self.pane(DETAILS) {
            pane.animator().setCollapsed(!any);
        }
    }

    /// For what can only be done in the panel, however it was left.
    fn open_details(&self) {
        if let Some(pane) = self.pane(DETAILS) {
            pane.setCollapsed(false);
        }
    }

    /// Follows a change of the setting at once.
    fn apply_details_setting(&self) {
        let any = !self.ivars().state.borrow().picked.is_empty();
        let collapsed = match self.settings().details {
            DETAILS_AUTO => !any,
            settings::DETAILS_ALWAYS => false,
            _ => return,
        };
        if let Some(pane) = self.pane(DETAILS) {
            pane.setCollapsed(collapsed);
        }
    }

    /// Unlike the stock actions this also works while another window is active.
    fn switch_pane(&self, index: usize) {
        self.show_window();
        if let Some(pane) = self.pane(index) {
            pane.animator().setCollapsed(!pane.isCollapsed());
        }
    }

    /// Whether a command that depends on where the user is would do anything.
    fn has_effect(&self, action: Sel) -> bool {
        let state = self.ivars().state.borrow();
        if action == sel!(goBack:) {
            state.trail.can_go_back()
        } else if action == sel!(goForward:) {
            state.trail.can_go_forward()
        } else if action == sel!(undo:) {
            self.undo_manager().canUndo()
        } else if action == sel!(redo:) {
            self.undo_manager().canRedo()
        } else if action == sel!(revealCurrent:) {
            state.projects.get(state.project).is_some()
        } else if action == sel!(showOverview:) {
            !state.projects.is_empty()
        } else {
            true
        }
    }

    fn apply_settings(&self) {
        let settings = self.settings();
        settings.apply_appearance(&NSApplication::sharedApplication(self.mtm()));
        self.ui().table.setRowHeight(settings.row_height());
        self.update_badge();
        self.show_issues();
    }

    fn show_settings(&self) {
        let preferences = self
            .ivars()
            .preferences
            .get_or_init(|| SettingsWindow::new(self, self.mtm()));
        self.sync_settings();
        self.describe_bd();
        preferences.window.makeKeyAndOrderFront(None);
    }

    /// Brings the settings window in line with what is stored.
    fn sync_settings(&self) {
        let settings = Settings::load();
        self.ivars().settings.set(Some(settings));
        if let Some(preferences) = self.ivars().preferences.get() {
            preferences.show(&settings, &hidden_columns());
        }
    }

    /// Names the `bd` in use. Running it takes a moment, so not on this thread.
    fn describe_bd(&self) {
        std::thread::spawn(|| {
            let binary = bd::binary();
            let text = match bd::version(&binary) {
                Ok(version) => format!("{version}\n{}", binary.display()),
                Err(error) => format!("{error}\nInstall it with: brew install beads"),
            };
            DispatchQueue::main().exec_async(move || {
                with_controller(|c| {
                    if let Some(preferences) = c.ivars().preferences.get() {
                        preferences.show_bd(&text);
                    }
                });
            });
        });
    }

    /// Another `bd`, or all settings back to their defaults.
    fn bd_changed(&self) {
        bd::set_binary(settings::chosen_bd());
        self.sync_settings();
        self.apply_settings();
        self.describe_bd();
        let count = self.ivars().state.borrow().projects.len();
        (0..count).for_each(|i| self.load(i));
    }

    fn pick_bd(&self) {
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setShowsHiddenFiles(true);
        panel.setMessage(Some(ns_string!("Choose the bd command line tool")));
        panel.setPrompt(Some(ns_string!("Use")));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let Some(path) = panel.URL().and_then(|url| url.path()) else {
            return;
        };
        let path = PathBuf::from(path.to_string());
        if let Err(error) = bd::version(&path) {
            dialogs::error("This is not the bd command", &error, self);
            return;
        }
        settings::choose_bd(Some(&path));
        self.bd_changed();
    }

    /// A sprint is browsed as a whole, a project opens in the preferred view.
    fn open_selection(&self) {
        let filter = if self.ivars().state.borrow().sprint.is_some() {
            Filter::All
        } else {
            OPEN_WITH[self.settings().open_with as usize]
        };
        self.set_filter(filter);
        self.show_issues();
    }

    /// Redraws once a minute while something is running. The start page always
    /// shows how long ago things happened.
    fn tick(&self) {
        let ticking = {
            let state = self.ivars().state.borrow();
            state.overview
                || state
                    .snapshot()
                    .is_some_and(|s| !s.in_progress(None).is_empty())
        };
        if ticking && time::now() / 60 != self.ivars().minute.get() {
            self.show_issues();
        }
    }

    /// Everything that can be created, for the "+" button.
    fn new_menu(&self) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        let add = |title: &str, kind: &str, icon: &str| {
            let item = widgets::menu_item(title, sel!(newItem:), kind, self);
            item.setImage(symbol(icon).as_deref());
            menu.addItem(&item);
        };
        for (title, kind, icon) in compose::KINDS {
            add(&format!("New {title}…"), kind, icon);
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        add("New Sprint…", "sprint", "flag");
        menu
    }

    fn apply_hidden_columns(&self) {
        let hidden = hidden_columns();
        for column in self.ui().table.tableColumns().iter() {
            column.setHidden(hidden.contains(&column.identifier().to_string()));
        }
    }

    /// Carries the project list over from the app's earlier name, once.
    fn migrate_defaults(&self) {
        // Only the installed app has this identifier; development builds and
        // tests must not pick up the user's projects.
        let installed = NSBundle::mainBundle()
            .bundleIdentifier()
            .is_some_and(|id| id.to_string() == BUNDLE_ID);
        if !installed {
            return;
        }
        let defaults = NSUserDefaults::standardUserDefaults();
        let key = NSString::from_str(PROJECTS_KEY);
        if defaults.objectForKey(&key).is_some() {
            return;
        }
        let old = defaults
            .persistentDomainForName(&NSString::from_str(OLD_DOMAIN))
            .and_then(|domain| domain.objectForKey(&key));
        if let Some(projects) = old {
            unsafe { defaults.setObject_forKey(Some(&projects), &key) };
        }
    }

    /// Appends to the activity log and refreshes the window if it is open.
    fn record(&self, entries: Vec<Entry>) {
        // A log that cannot be written must not get in the way of the edit.
        if let Err(error) = journal::append(&support_dir().join(LOG_FILE), &entries) {
            eprintln!("activity log: {error}");
        }
        if let Some(activity) = self.ivars().activity.get()
            && activity.window().isVisible()
        {
            self.fill_activity(activity);
        }
    }

    fn fill_activity(&self, activity: &history::History) {
        let project: Vec<Entry> = self
            .ivars()
            .state
            .borrow()
            .projects
            .iter()
            .filter_map(|p| p.snapshot.as_ref().map(|s| (p.name(), s)))
            .flat_map(|(name, snapshot)| journal::from_project(&name, snapshot))
            .collect();
        activity.set_entries(project, journal::load(&support_dir().join(LOG_FILE)));
    }

    fn show_activity(&self) {
        let activity = self.ivars().activity.get_or_init(|| {
            let this: &AnyObject = self.as_ref();
            // SAFETY: the controller lives as long as the application.
            let owner = unsafe { Retained::retain(this as *const AnyObject as *mut AnyObject) };
            history::History::new(owner.expect("self"), self.mtm())
        });
        self.fill_activity(activity);
        activity.window().makeKeyAndOrderFront(None);
    }

    /// Opens the task of an activity line in the main window.
    fn reveal_change(&self, row: usize) {
        let Some(entry) = self.ivars().activity.get().and_then(|a| a.entry(row)) else {
            return;
        };
        let found = {
            let mut state = self.ivars().state.borrow_mut();
            let found = state.projects.iter().position(|p| {
                p.name() == entry.project
                    && p.snapshot
                        .as_ref()
                        .is_some_and(|s| s.get(&entry.id).is_some())
            });
            if let Some(index) = found {
                state.project = index;
                state.sprint = None;
                state.clear_filters();
            }
            found
        };
        if found.is_some() {
            self.show_window();
            self.rebuild_sidebar();
            self.open_issue(&entry.id);
        }
    }

    fn toggle_column_of(&self, item: &NSMenuItem) {
        let Some(identifier) = item
            .representedObject()
            .and_then(|o| o.downcast::<NSString>().ok())
        else {
            return;
        };
        let Some(column) = self.ui().table.tableColumnWithIdentifier(&identifier) else {
            return;
        };
        self.hide_column(&identifier, !column.isHidden());
        item.setState(if column.isHidden() {
            NSControlStateValueOff
        } else {
            NSControlStateValueOn
        });
    }

    fn hide_column(&self, identifier: &NSString, hide: bool) {
        let table = &self.ui().table;
        let Some(column) = table.tableColumnWithIdentifier(identifier) else {
            return;
        };
        column.setHidden(hide);
        table.sizeToFit();
        let hidden: Vec<Retained<NSString>> = table
            .tableColumns()
            .iter()
            .filter(|c| c.isHidden())
            .map(|c| c.identifier())
            .collect();
        let array = NSArray::from_retained_slice(&hidden);
        unsafe {
            NSUserDefaults::standardUserDefaults()
                .setObject_forKey(Some(&array), &NSString::from_str(HIDDEN_KEY));
        }
        self.sync_settings();
    }

    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        // SAFETY: plain NSObject init.
        unsafe { msg_send![super(this), init] }
    }

    fn ui(&self) -> &Ui {
        self.ivars().ui.get().expect("window is built at launch")
    }

    fn target(&self, control: &NSControl, action: Sel) {
        unsafe {
            control.setTarget(Some(self));
            control.setAction(Some(action));
        }
    }

    fn build_window(&self) {
        let mtm = self.mtm();
        let sidebar = views::sidebar(mtm);
        let list = views::list(mtm);
        let detail = views::detail(mtm);
        let overview = overview::Overview::new(mtm);
        overview.view().setHidden(true);

        unsafe {
            sidebar
                .outline
                .setDataSource(Some(ProtocolObject::from_ref(self)));
            sidebar
                .outline
                .setDelegate(Some(ProtocolObject::from_ref(self)));
            list.table
                .setDataSource(Some(ProtocolObject::from_ref(self)));
            list.table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
        unsafe { list.table.setTarget(Some(self)) };
        unsafe { list.table.setAction(Some(sel!(cellClicked:))) };
        unsafe { list.table.setDoubleAction(Some(sel!(renameTask:))) };
        list.table
            .setDraggingSourceOperationMask_forLocal(NSDragOperation::Copy, false);
        sidebar
            .outline
            .registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
        self.target(&sidebar.add_button, sel!(addProject:));
        self.target(&list.bar, sel!(run:));

        let menu = NSMenu::new(mtm);
        for (title, action) in [
            ("Show in Finder", sel!(revealProject:)),
            ("Copy Path", sel!(copyProjectPath:)),
            ("Remove from List", sel!(removeProject:)),
        ] {
            let item = unsafe {
                menu.addItemWithTitle_action_keyEquivalent(
                    &NSString::from_str(title),
                    Some(action),
                    ns_string!(""),
                )
            };
            unsafe { item.setTarget(Some(self)) };
        }
        unsafe { sidebar.outline.setMenu(Some(&menu)) };
        unsafe { list.table.setMenu(Some(&self.context_menu())) };
        unsafe { overview.table().setMenu(Some(&self.context_menu())) };
        let pages = views::pages(&[&list.view, overview.view()], mtm);

        let split = NSSplitViewController::new(mtm);
        let controller = |view: &NSView| {
            let controller = NSViewController::new(mtm);
            controller.setView(view);
            controller
        };
        let left = NSSplitViewItem::sidebarWithViewController(&controller(&sidebar.view));
        left.setMinimumThickness(240.0);
        left.setMaximumThickness(340.0);
        let middle = NSSplitViewItem::splitViewItemWithViewController(&controller(&pages));
        middle.setMinimumThickness(480.0);
        let right = NSSplitViewItem::inspectorWithViewController(&controller(&detail.view));
        right.setMinimumThickness(300.0);
        right.setMaximumThickness(720.0);
        right.setCollapsed(true);
        for item in [&left, &middle, &right] {
            split.addSplitViewItem(item);
        }

        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1320.0, 800.0));
        // SAFETY: the window is kept alive by `Ui`, so it must not release itself.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setContentViewController(Some(&split));
        window.setContentSize(frame.size);
        window.setTitle(ns_string!("Beads Tasks"));
        // The path in the toolbar says more than a title can.
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);

        let path = NSPathControl::initWithFrame(
            NSPathControl::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, 24.0)),
        );
        path.setPathStyle(NSPathStyle::Standard);
        path.setBackgroundColor(Some(&NSColor::clearColor()));
        self.target(&path, sel!(crumbClicked:));

        let nav = NSSegmentedControl::initWithFrame(
            NSSegmentedControl::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(64.0, 24.0)),
        );
        nav.setSegmentCount(2);
        nav.setTrackingMode(NSSegmentSwitchTracking::Momentary);
        for (segment, icon) in ["chevron.left", "chevron.right"].into_iter().enumerate() {
            nav.setImage_forSegment(symbol(icon).as_deref(), segment as isize);
            nav.setEnabled_forSegment(false, segment as isize);
        }
        self.target(&nav, sel!(navigate:));

        let search = unsafe {
            NSButton::buttonWithTitle_target_action(
                ns_string!("Search or run"),
                Some(self),
                Some(sel!(showPalette:)),
                mtm,
            )
        };
        search.setImage(symbol("magnifyingglass").as_deref());
        search.setImagePosition(NSCellImagePosition::ImageLeading);
        search.setAlignment(NSTextAlignment::Left);
        search.setBordered(false);
        search.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        search.setToolTip(Some(ns_string!("⌘K, or ⌘F to narrow this list")));

        let ui = Ui {
            window: window.clone(),
            outline: sidebar.outline,
            overview,
            list: list.view,
            notice: list.notice,
            bar: list.bar,
            tiles: list.tiles,
            table: list.table,
            empty: list.empty,
            inspector: detail.scroll,
            document: detail.document,
            search,
            path,
            rules: list.rules,
            nav,
        };
        assert!(self.ivars().ui.set(ui).is_ok(), "window built twice");

        let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), ns_string!("main"));
        toolbar.setDelegate(Some(ProtocolObject::from_ref(self)));
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        window.setToolbar(Some(&toolbar));
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);

        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        if let Some(header) = self.ui().table.headerView() {
            let menu = NSMenu::new(mtm);
            menu.setDelegate(Some(ProtocolObject::from_ref(self)));
            unsafe { header.setMenu(Some(&menu)) };
        }
        self.apply_hidden_columns();
        window.center();
        window.setFrameAutosaveName(ns_string!("main"));
        self.set_filter(OPEN_WITH[self.settings().open_with as usize]);
        self.apply_settings();
        self.apply_details_setting();
        self.show_window();
    }

    fn make_toolbar_item(&self, identifier: &NSString) -> Option<Retained<NSToolbarItem>> {
        let mtm = self.mtm();
        match identifier.to_string().as_str() {
            NAV_ITEM => {
                let item =
                    NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
                item.setLabel(ns_string!("Back/Forward"));
                item.setNavigational(true);
                item.setView(Some(&self.ui().nav));
                Some(item)
            }
            PATH_ITEM => {
                let item =
                    NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
                item.setLabel(ns_string!("Location"));
                // The toolbar draws its capsule tight around the view, so
                // the path brings its own margins.
                let path = &self.ui().path;
                let holder = NSView::new(mtm);
                path.setTranslatesAutoresizingMaskIntoConstraints(false);
                holder.addSubview(path);
                widgets::pin(&[
                    path.leadingAnchor()
                        .constraintEqualToAnchor_constant(&holder.leadingAnchor(), 14.0),
                    path.trailingAnchor()
                        .constraintEqualToAnchor_constant(&holder.trailingAnchor(), -14.0),
                    path.centerYAnchor()
                        .constraintEqualToAnchor(&holder.centerYAnchor()),
                    holder.heightAnchor().constraintEqualToConstant(30.0),
                ]);
                item.setView(Some(&holder));
                Some(item)
            }
            HISTORY_ITEM => {
                let item =
                    NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
                item.setLabel(ns_string!("Activity"));
                item.setToolTip(Some(ns_string!("Recent changes (⌘Y)")));
                item.setImage(symbol("clock.arrow.circlepath").as_deref());
                item.setBordered(true);
                unsafe {
                    item.setTarget(Some(self));
                    item.setAction(Some(sel!(showActivity:)));
                }
                Some(item)
            }
            NEW_ITEM => {
                let item = NSMenuToolbarItem::initWithItemIdentifier(
                    NSMenuToolbarItem::alloc(mtm),
                    identifier,
                );
                item.setLabel(ns_string!("New"));
                item.setToolTip(Some(ns_string!("New task (⌘N)")));
                item.setImage(symbol("plus").as_deref());
                item.setBordered(true);
                item.setMenu(&self.new_menu());
                Some(item.into_super())
            }
            SEARCH_ITEM => {
                let item =
                    NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
                item.setLabel(ns_string!("Search or run"));
                let search = &self.ui().search;
                let holder = NSView::new(mtm);
                search.setTranslatesAutoresizingMaskIntoConstraints(false);
                holder.addSubview(search);
                widgets::pin(&[
                    search
                        .leadingAnchor()
                        .constraintEqualToAnchor_constant(&holder.leadingAnchor(), 12.0),
                    search
                        .trailingAnchor()
                        .constraintEqualToAnchor_constant(&holder.trailingAnchor(), -12.0),
                    search
                        .heightAnchor()
                        .constraintEqualToAnchor(&holder.heightAnchor()),
                    search
                        .centerYAnchor()
                        .constraintEqualToAnchor(&holder.centerYAnchor()),
                    search.widthAnchor().constraintEqualToConstant(170.0),
                    holder.heightAnchor().constraintEqualToConstant(30.0),
                ]);
                item.setView(Some(&holder));
                Some(item)
            }
            REFRESH_ITEM => {
                let item =
                    NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
                item.setLabel(ns_string!("Refresh"));
                item.setToolTip(Some(ns_string!("Refresh (⌘R)")));
                item.setImage(symbol("arrow.clockwise").as_deref());
                item.setBordered(true);
                unsafe {
                    item.setTarget(Some(self));
                    item.setAction(Some(sel!(refresh:)));
                }
                Some(item)
            }
            _ => None,
        }
    }

    fn show_window(&self) {
        self.ui().window.makeKeyAndOrderFront(None);
    }

    fn restore_projects(&self) {
        let defaults = NSUserDefaults::standardUserDefaults();
        let mut paths: Vec<PathBuf> = defaults
            .stringArrayForKey(&NSString::from_str(PROJECTS_KEY))
            .map(|list| list.iter().map(|s| PathBuf::from(s.to_string())).collect())
            .unwrap_or_default();
        // Folders given on the command line are added as well.
        paths.extend(
            std::env::args_os()
                .skip(1)
                .map(PathBuf::from)
                .filter(|p| p.join(".beads").is_dir()),
        );
        for path in paths {
            self.add_project(path);
        }
        {
            let mut state = self.ivars().state.borrow_mut();
            state.overview = !state.projects.is_empty();
        }
        self.rebuild_sidebar();
        self.show_issues();
    }

    fn save_projects(&self) {
        let paths: Vec<Retained<NSString>> = self
            .ivars()
            .state
            .borrow()
            .projects
            .iter()
            .map(|p| NSString::from_str(&p.path.to_string_lossy()))
            .collect();
        let array = NSArray::from_retained_slice(&paths);
        unsafe {
            NSUserDefaults::standardUserDefaults()
                .setObject_forKey(Some(&array), &NSString::from_str(PROJECTS_KEY));
        }
    }

    /// Adds the project unless it is already listed and returns its index.
    fn add_project(&self, path: PathBuf) -> usize {
        let known = self
            .ivars()
            .state
            .borrow()
            .projects
            .iter()
            .position(|p| p.path == path);
        if let Some(index) = known {
            return index;
        }
        let index = {
            let mut state = self.ivars().state.borrow_mut();
            state.projects.push(Project::new(path));
            state.projects.len() - 1
        };
        self.save_projects();
        self.load(index);
        index
    }

    fn pick_folder(&self) {
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setAllowsMultipleSelection(true);
        panel.setShowsHiddenFiles(false);
        panel.setMessage(Some(ns_string!(
            "Choose a project folder that contains .beads"
        )));
        panel.setPrompt(Some(ns_string!("Add")));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let mut rejected = Vec::new();
        for url in panel.URLs().iter() {
            let Some(path) = url.path().map(|p| PathBuf::from(p.to_string())) else {
                continue;
            };
            // Picking the .beads folder itself means the project around it.
            let path = match path.file_name() {
                Some(name) if name == ".beads" => {
                    path.parent().map(Path::to_path_buf).unwrap_or(path)
                }
                _ => path,
            };
            if path.join(".beads").is_dir() {
                let index = self.add_project(path);
                let mut state = self.ivars().state.borrow_mut();
                state.overview = false;
                state.project = index;
                state.sprint = None;
                state.selected = None;
                state.picked.clear();
            } else {
                rejected.push(path.display().to_string());
            }
        }
        self.rebuild_sidebar();
        self.show_issues();
        if !rejected.is_empty() {
            let alert = NSAlert::new(self.mtm());
            alert.setMessageText(ns_string!("No .beads directory"));
            alert.setInformativeText(&NSString::from_str(&rejected.join("\n")));
            alert.runModal();
        }
    }

    fn reveal(&self, index: usize) {
        let Some(path) = self
            .ivars()
            .state
            .borrow()
            .projects
            .get(index)
            .map(|p| p.path.clone())
        else {
            return;
        };
        show_in_finder(&path);
    }

    fn clicked_project(&self) -> Option<usize> {
        let outline = &self.ui().outline;
        let row = match outline.clickedRow() {
            -1 => outline.selectedRow(),
            row => row,
        };
        let key = outline.itemAtRow(row)?.downcast::<NSString>().ok()?;
        let state = self.ivars().state.borrow();
        state.node(&key).map(|n| n.project)
    }

    fn remove_clicked_project(&self) {
        let Some(index) = self.clicked_project() else {
            return;
        };
        let name = self
            .ivars()
            .state
            .borrow()
            .projects
            .get(index)
            .map(Project::name);
        let Some(name) = name else {
            return;
        };
        let question = format!("Remove {name} from the list?");
        let detail = "The folder and its tasks stay on disk.";
        if !dialogs::confirm("folder.circle.fill", &question, detail, "Remove", self) {
            return;
        }
        {
            let mut state = self.ivars().state.borrow_mut();
            state.projects.remove(index);
            state.overview &= !state.projects.is_empty();
            state.project = 0;
            state.sprint = None;
            state.selected = None;
            state.picked.clear();
        }
        self.save_projects();
        self.rebuild_sidebar();
        self.show_issues();
    }

    /// Reads the project on a background thread and reports back on the main one.
    fn load(&self, index: usize) {
        let path = {
            let mut state = self.ivars().state.borrow_mut();
            let Some(project) = state.projects.get_mut(index) else {
                return;
            };
            if project.loading {
                project.again = true;
                return;
            }
            project.loading = true;
            project.stamp = bd::stamp(&project.path);
            project.path.clone()
        };
        std::thread::spawn(move || {
            let result = bd::load(&path);
            DispatchQueue::main().exec_async(move || {
                CONTROLLER.with(|c| {
                    if let Some(controller) = c.get() {
                        controller.loaded(&path, result);
                    }
                });
            });
        });
    }

    fn loaded(&self, path: &Path, result: Result<Snapshot, String>) {
        let (current, index, again) = {
            let mut state = self.ivars().state.borrow_mut();
            let Some(index) = state.projects.iter().position(|p| p.path == path) else {
                return;
            };
            let writing = self.ivars().pending.get() > 0;
            let project = &mut state.projects[index];
            project.loading = false;
            let again = std::mem::take(&mut project.again);
            match result {
                // Would undo on screen what is still being written.
                Ok(_) if writing => {}
                Ok(snapshot) => {
                    project.snapshot = Some(snapshot);
                    project.error = None;
                }
                // Keep the last good data: a busy database is a passing error.
                Err(error) => project.error = Some(error),
            }
            (index == state.project, index, again)
        };
        self.rebuild_sidebar();
        self.update_badge();
        let reveal = if current {
            self.ivars().state.borrow_mut().reveal.take()
        } else {
            None
        };
        if let Some(id) = reveal {
            self.open_issue(&id);
        } else if current || self.on_overview() {
            self.show_issues();
        }
        if again {
            self.load(index);
        }
        if current {
            self.show_guide_once();
        }
    }

    /// The Dock shows how many tasks are being worked on.
    fn update_badge(&self) {
        let running: usize = self
            .ivars()
            .state
            .borrow()
            .projects
            .iter()
            .filter_map(|p| p.snapshot.as_ref())
            .map(|s| s.in_progress(None).len())
            .sum();
        let shown = running > 0 && self.settings().badge;
        let text = shown.then(|| NSString::from_str(&running.to_string()));
        NSApplication::sharedApplication(self.mtm())
            .dockTile()
            .setBadgeLabel(text.as_deref());
    }

    fn reload_changed(&self) {
        if !self.settings().auto_refresh {
            return;
        }
        let changed: Vec<usize> = self
            .ivars()
            .state
            .borrow()
            .projects
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.loading && bd::stamp(&p.path) != p.stamp)
            .map(|(i, _)| i)
            .collect();
        changed.into_iter().for_each(|i| self.load(i));
    }

    fn rebuild_sidebar(&self) {
        let ui = self.ui();
        // The old tree must outlive the reload, the outline still points at it.
        let (old_tree, selected_key) = {
            let mut state = self.ivars().state.borrow_mut();
            let tree: Vec<Node> = state
                .projects
                .iter()
                .enumerate()
                .map(|(index, project)| Node {
                    key: NSString::from_str(&format!("p\u{1f}{}", project.path.display())),
                    project: index,
                    sprint: None,
                    title: project.name(),
                    icon: "folder",
                    tip: project.tip(),
                    children: project
                        .snapshot
                        .iter()
                        .flat_map(Snapshot::sprints)
                        .map(|sprint| (sprint_icon(&sprint), tips::sprint(&sprint), sprint))
                        .map(
                            |(
                                icon,
                                tip,
                                Sprint {
                                    label, done, total, ..
                                },
                            )| Node {
                                key: NSString::from_str(&format!(
                                    "s\u{1f}{}\u{1f}{label}",
                                    project.path.display()
                                )),
                                project: index,
                                title: format!("{label}  {done}/{total}"),
                                sprint: Some(label),
                                icon,
                                tip,
                                children: Vec::new(),
                            },
                        )
                        .collect(),
                })
                .collect();
            state
                .header
                .get_or_insert_with(|| NSString::from_str("Projects"));
            state.home = (!tree.is_empty()).then(|| NSString::from_str("Overview"));
            let selected = if state.overview {
                state.home.clone()
            } else {
                tree.iter()
                    .flat_map(|p| std::iter::once(p).chain(&p.children))
                    .find(|n| n.project == state.project && n.sprint == state.sprint)
                    .map(|n| n.key.clone())
            };
            (std::mem::replace(&mut state.tree, tree), selected)
        };

        // Projects open when their sprints first arrive; later the user's choice is kept.
        let collapsed: Vec<Retained<NSString>> = old_tree
            .iter()
            .filter(|n| !n.children.is_empty())
            .filter(|n| unsafe { !ui.outline.isItemExpanded(Some(&n.key)) })
            .map(|n| n.key.clone())
            .collect();

        self.ivars().reloading.set(true);
        ui.outline.reloadData();
        let (header, keys) = {
            let state = self.ivars().state.borrow();
            let keys: Vec<_> = state.tree.iter().map(|n| n.key.clone()).collect();
            (state.header.clone().expect("set above"), keys)
        };
        unsafe {
            ui.outline.expandItem(Some(&header));
            for key in keys
                .iter()
                .filter(|k| !collapsed.iter().any(|c| c.isEqualToString(k)))
            {
                ui.outline.expandItem(Some(key));
            }
            if let Some(key) = selected_key {
                let row = ui.outline.rowForItem(Some(&key));
                if row >= 0 {
                    ui.outline.selectRowIndexes_byExtendingSelection(
                        &NSIndexSet::indexSetWithIndex(row as usize),
                        false,
                    );
                }
            }
        }
        ui.outline.sizeLastColumnToFit();
        self.ivars().reloading.set(false);
        drop(old_tree);
    }

    fn sidebar_cell(&self, key: &NSString) -> Retained<NSView> {
        let mtm = self.mtm();
        let state = self.ivars().state.borrow();
        if state.is_home(key) {
            let cell = views::cell(ns_string!("home"), true, mtm);
            // SAFETY: the cell owns both views.
            unsafe {
                if let Some(label) = cell.textField() {
                    label.setStringValue(key);
                }
                if let Some(image) = cell.imageView() {
                    image.setImage(symbol("square.grid.2x2").as_deref());
                }
            }
            return cell.into_super();
        }
        let Some(node) = state.node(key) else {
            let cell = views::cell(ns_string!("header"), false, mtm);
            if let Some(label) = unsafe { cell.textField() } {
                label.setStringValue(key);
            }
            return cell.into_super();
        };
        let cell = views::cell(ns_string!("node"), true, mtm);
        let project = &state.projects[node.project];
        let (title, icon) = match &node.sprint {
            Some(_) => (node.title.clone(), node.icon),
            None => {
                let badge = match &project.snapshot {
                    Some(s) => {
                        format!("  {}", s.unfinished())
                    }
                    None if project.loading => "  …".into(),
                    None => String::new(),
                };
                let icon = if project.error.is_some() {
                    "exclamationmark.triangle"
                } else {
                    "folder"
                };
                (format!("{}{badge}", node.title), icon)
            }
        };
        if let Some(label) = unsafe { cell.textField() } {
            label.setStringValue(&NSString::from_str(&title));
        }
        if let Some(image) = unsafe { cell.imageView() } {
            image.setImage(symbol(icon).as_deref());
            if icon == ACTIVE_ICON {
                image.setContentTintColor(Some(&NSColor::systemBlueColor()));
            }
        }
        cell.setToolTip(Some(&NSString::from_str(&node.tip)));
        cell.into_super()
    }

    fn set_filter(&self, filter: Filter) {
        let index = Filter::ALL.iter().position(|&f| f == filter).unwrap_or(0);
        self.ivars().filter.set(index);
    }

    fn filter(&self) -> Filter {
        Filter::ALL[self.ivars().filter.get().min(Filter::ALL.len() - 1)]
    }

    /// Recomputes the visible rows and redraws header, table and inspector.
    fn show_issues(&self) {
        let ui = self.ui();
        let filter = self.filter();
        let settings = self.settings();
        let now = time::now();
        self.ivars().minute.set(now / 60);
        let overview = self.on_overview();
        ui.overview.view().setHidden(!overview);
        ui.list.setHidden(overview);
        if overview {
            ui.window.setTitle(ns_string!("Overview"));
            self.fill_overview();
            self.show_crumbs();
            self.show_detail();
            return;
        }
        let (figures, notice, counts, empty, title, selected_rows) = {
            let mut state = self.ivars().state.borrow_mut();
            let State {
                projects,
                project,
                sprint,
                search,
                rows,
                sort,
                picked,
                rules,
                ..
            } = &mut *state;
            let current = projects.get(*project);
            let snapshot = current.and_then(|p| p.snapshot.as_ref());
            let sprint = sprint.as_deref();

            *rows = snapshot.map_or_else(Vec::new, |s| s.rows(filter, sprint, search));
            if let Some(s) = snapshot {
                *rows = filter::apply(s, std::mem::take(rows), rules, now);
            }
            // Sorting by a column replaces the sections with one flat list.
            if let (Some(s), Some((key, ascending))) = (snapshot, sort.as_ref()) {
                let mut indices: Vec<usize> = rows
                    .iter()
                    .filter_map(|row| match row {
                        Row::Issue(i) => Some(*i),
                        Row::Section(..) => None,
                    })
                    .collect();
                s.sort(&mut indices, key, *ascending, now);
                *rows = indices.into_iter().map(Row::Issue).collect();
            }

            let counts = Filter::ALL.map(|f| snapshot.map_or(0, |s| s.count(f, sprint)));
            let figures = snapshot.map(|s| s.figures(sprint, now));
            let notice = current
                .filter(|p| p.snapshot.is_some())
                .and_then(|p| p.error.as_ref())
                .map(|error| format!("Refresh failed: {error}"));
            let empty = match current {
                None => "Add a project folder with .beads (⌘O)".to_string(),
                Some(p) if p.snapshot.is_none() => {
                    p.error.clone().unwrap_or_else(|| "Loading…".into())
                }
                Some(_) if rows.is_empty() && !(rules.is_empty() && search.is_empty()) => {
                    "No tasks match the filters".into()
                }
                Some(_) if rows.is_empty() => "No tasks in this view".into(),
                Some(_) => String::new(),
            };
            let title = current.map(Project::name);
            let selected_rows: Vec<usize> = (0..rows.len())
                .filter(|&row| match rows[row] {
                    Row::Issue(i) => snapshot.is_some_and(|s| picked.contains(&s.issues[i].id)),
                    Row::Section(..) => false,
                })
                .collect();
            (figures, notice, counts, empty, title, selected_rows)
        };

        ui.window.setTitle(&NSString::from_str(
            title.as_deref().unwrap_or("Beads Tasks"),
        ));
        ui.notice
            .setStringValue(&NSString::from_str(notice.as_deref().unwrap_or("")));
        ui.notice.setHidden(notice.is_none());
        ui.tiles.setHidden(figures.is_none());
        // The tiles are the filter control and stay; the bar is optional.
        ui.bar.setHidden(figures.is_none() || !settings.overview);
        if let Some(figures) = figures {
            header::show(&ui.bar, &ui.tiles, &figures, &counts, filter, self);
        }
        self.show_crumbs();
        self.show_rules();
        ui.empty.setStringValue(&NSString::from_str(&empty));
        ui.empty.setHidden(empty.is_empty());

        self.ivars().reloading.set(true);
        ui.table.reloadData();
        let indexes = NSMutableIndexSet::new();
        selected_rows.iter().for_each(|&row| indexes.addIndex(row));
        ui.table
            .selectRowIndexes_byExtendingSelection(&indexes, false);
        ui.table.sizeToFit();
        self.ivars().reloading.set(false);
        self.show_detail();
    }

    /// Rebuilds the inspector when what it shows has changed. A refresh from
    /// outside never interrupts typing; an action of the user always redraws.
    fn show_detail(&self) {
        self.note_place();
        self.arrange_details();
        let ui = self.ui();
        let typing = ui.window.firstResponder().is_some_and(|r| {
            r.downcast::<NSView>()
                .is_ok_and(|v| v.isDescendantOf(&ui.document))
        });
        let mut state = self.ivars().state.borrow_mut();
        let force = std::mem::take(&mut state.force);
        let ids = state.picked.clone();
        // The editor belongs to one task; selecting another closes it.
        if state
            .editing
            .as_ref()
            .is_some_and(|(id, _)| ids != [id.clone()])
        {
            state.editing = None;
            state.fields.editor = None;
        }
        let editing = state.editing.as_ref().map(|(_, text)| *text);
        let same = state.drawn.0 == ids;
        let snapshot = state.snapshot();
        let issues: Vec<&Issue> = ids
            .iter()
            .filter_map(|id| snapshot.and_then(|s| s.get(id)))
            .collect();
        let running = issues
            .iter()
            .any(|i| i.status == "in_progress")
            .then(|| time::now() / 60);
        let signature = format!("{issues:?}{editing:?}{running:?}");
        if same && !force && (state.drawn.1 == signature || typing) {
            return;
        }
        let draft = state
            .fields
            .editor
            .as_ref()
            .filter(|_| same)
            .map(|e| e.string().to_string());
        let comment = state
            .fields
            .comment
            .as_ref()
            .filter(|_| same)
            .map(|c| c.stringValue().to_string())
            .unwrap_or_default();
        state.drawn = (ids.clone(), signature);
        // Removing a focused field ends its editing, which calls back in here.
        let old = std::mem::take(&mut state.fields);
        drop(state);

        let scroll = ui.inspector.contentView().bounds().origin;
        let (stack, fields) = {
            let state = self.ivars().state.borrow();
            match (state.snapshot(), ids.as_slice()) {
                (Some(snapshot), [id]) if snapshot.get(id).is_some() => {
                    let content = detail::Content {
                        snapshot,
                        issue: snapshot.get(id).expect("checked above"),
                        editing,
                        draft,
                        comment,
                    };
                    detail::render(&content, self)
                }
                (Some(snapshot), [_, _, ..]) => (
                    detail::render_many(snapshot, &ids, self),
                    detail::Fields::default(),
                ),
                _ => (
                    detail::placeholder("No selection", self),
                    detail::Fields::default(),
                ),
            }
        };
        for view in ui.document.subviews().iter() {
            view.removeFromSuperview();
        }
        drop(old);
        stack.setTranslatesAutoresizingMaskIntoConstraints(false);
        ui.document.addSubview(&stack);
        widgets::pin(&[
            stack
                .topAnchor()
                .constraintEqualToAnchor_constant(&ui.document.topAnchor(), 14.0),
            stack
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&ui.document.leadingAnchor(), 16.0),
            stack
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&ui.document.trailingAnchor(), -16.0),
            stack
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&ui.document.bottomAnchor(), -16.0),
        ]);
        ui.inspector.layoutSubtreeIfNeeded();
        // Only another task starts from the top; a refresh keeps the position.
        let origin = if same { scroll } else { NSPoint::new(0.0, 0.0) };
        ui.document.scrollPoint(origin);
        self.ivars().state.borrow_mut().fields = fields;
    }

    /// Follows a dependency link, switching the view so the target is listed.
    fn open_issue(&self, id: &str) {
        if self
            .ivars()
            .state
            .borrow()
            .snapshot()
            .is_none_or(|s| s.get(id).is_none())
        {
            return;
        }
        self.leave_overview();
        {
            let mut state = self.ivars().state.borrow_mut();
            state.selected = Some(id.to_string());
            state.picked = vec![id.to_string()];
            state.editing = None;
        }
        let visible = {
            let state = self.ivars().state.borrow();
            state.snapshot().is_some_and(|s| {
                let rows = s.rows(self.filter(), state.sprint.as_deref(), &state.search);
                filter::apply(s, rows, &state.rules, crate::time::now())
                    .iter()
                    .any(|row| matches!(row, Row::Issue(i) if s.issues[*i].id == id))
            })
        };
        if !visible {
            {
                let mut state = self.ivars().state.borrow_mut();
                state.sprint = None;
                state.clear_filters();
            }
            self.set_filter(Filter::All);
            self.rebuild_sidebar();
        }
        self.show_issues();
        let table = &self.ui().table;
        if table.selectedRow() >= 0 {
            table.scrollRowToVisible(table.selectedRow());
        }
    }

    /// Remembers what is shown for back and forward.
    fn note_place(&self) {
        if let Some(place) = self.current_place() {
            self.ivars().state.borrow_mut().trail.visit(place);
        }
        self.enable_nav();
    }

    fn enable_nav(&self) {
        let state = self.ivars().state.borrow();
        let nav = &self.ui().nav;
        nav.setEnabled_forSegment(state.trail.can_go_back(), 0);
        nav.setEnabled_forSegment(state.trail.can_go_forward(), 1);
    }

    fn go(&self, forward: bool) {
        let place = {
            let mut state = self.ivars().state.borrow_mut();
            let place = if forward {
                state.trail.forward()
            } else {
                state.trail.back()
            };
            let Some(place) = place else {
                return;
            };
            if place.is_overview() {
                drop(state);
                self.show_overview();
                return self.focus_table();
            }
            let Some(index) = state.projects.iter().position(|p| p.path == place.project) else {
                return;
            };
            if state.project != index {
                state.project = index;
                state.sprint = None;
                state.clear_filters();
            }
            place
        };
        if place.id.is_empty() {
            return self.browse(None);
        }
        self.rebuild_sidebar();
        self.open_issue(&place.id);
        self.enable_nav();
    }

    fn section_cell(&self, row: usize) -> Option<Retained<NSView>> {
        let heading = {
            let state = self.ivars().state.borrow();
            let Some(&Row::Section(title, count)) = state.rows.get(row) else {
                return None;
            };
            let snapshot = state.snapshot()?;
            let locked = state.rows[row + 1..]
                .iter()
                .map_while(|row| match row {
                    Row::Issue(i) => Some(&snapshot.issues[*i].id),
                    Row::Section(..) => None,
                })
                .filter(|id| snapshot.is_blocked(id))
                .count();
            match locked {
                0 => format!("{title} ({count})"),
                _ => format!("{title} ({} ready, {locked} blocked)", count - locked),
            }
        };
        let cell = views::cell(ns_string!("section"), false, self.mtm());
        if let Some(label) = unsafe { cell.textField() } {
            label.setStringValue(&NSString::from_str(&heading));
            label.setFont(Some(&NSFont::boldSystemFontOfSize(11.0)));
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        Some(cell.into_super())
    }

    fn active_row(&self, row: usize) -> Option<Retained<NSTableRowView>> {
        if !self.settings().highlight {
            return None;
        }
        let state = self.ivars().state.borrow();
        (state.issue_at(row)?.status == "in_progress")
            .then(|| row::ActiveRow::new(self.mtm()).into_super())
    }

    fn issue_cell(
        &self,
        table: &NSTableView,
        column: &NSString,
        row: usize,
    ) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let name = column.to_string();
        let cell = unsafe { table.makeViewWithIdentifier_owner(column, None) }
            .and_then(|v| v.downcast::<NSTableCellView>().ok())
            .unwrap_or_else(|| views::cell(column, name == "status", mtm));

        let state = self.ivars().state.borrow();
        let snapshot = state.snapshot()?;
        let issue = state.issue_at(row)?;
        let active = issue.status == "in_progress" && self.settings().highlight;
        let value = match name.as_str() {
            "queue" => snapshot
                .step(&issue.id)
                .map_or_else(String::new, |s| format!("{}/{}", s.step, s.of)),
            "sprint" => Snapshot::sprint_names(issue),
            "started" if issue.started_at.is_empty() => String::new(),
            "started" => detail::short_date_time(&issue.started_at),
            "elapsed" => issue
                .elapsed(time::now())
                .map_or_else(String::new, time::duration),
            "id" => issue.id.clone(),
            "title" => issue.title.clone(),
            "priority" => format!("P{}", issue.priority),
            _ => String::new(),
        };
        if let Some(label) = unsafe { cell.textField() } {
            label.setStringValue(&NSString::from_str(&value));
            let secondary = matches!(name.as_str(), "id" | "sprint" | "started");
            let color = if active && matches!(name.as_str(), "id" | "sprint" | "elapsed") {
                NSColor::systemBlueColor()
            } else if secondary {
                NSColor::secondaryLabelColor()
            } else {
                NSColor::labelColor()
            };
            label.setTextColor(Some(&color));
            // The full text appears over a cell that cuts it off.
            label.setAllowsExpansionToolTips(true);
            if name == "title" {
                // Cells are reused, so the weight is set for every row.
                let font = if active {
                    NSFont::boldSystemFontOfSize(13.0)
                } else {
                    NSFont::systemFontOfSize(13.0)
                };
                label.setFont(Some(&font));
            }
        }
        if let Some(image) = unsafe { cell.imageView() } {
            let (icon, color) = choices::status_icon(&issue.status, snapshot.is_blocked(&issue.id));
            image.setImage(symbol(icon).as_deref());
            image.setContentTintColor(Some(&color));
        }
        let tip = tips::cell(&name, snapshot, issue);
        cell.setToolTip(tip.map(|t| NSString::from_str(&t)).as_deref());
        Some(cell.into_super())
    }
}

const ACTIVE_ICON: &str = "circle.lefthalf.filled";

fn sprint_icon(sprint: &Sprint) -> &'static str {
    match sprint.state() {
        _ if sprint.in_progress > 0 => ACTIVE_ICON,
        SprintState::Done => "checkmark.circle",
        SprintState::Active => "flag.fill",
        SprintState::Queued => "flag",
        SprintState::Deferred => "moon.zzz",
    }
}

pub fn run() {
    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    let controller = Controller::new(mtm);
    CONTROLLER.with(|c| {
        let _ = c.set(controller.clone());
    });
    app.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
    #[cfg(debug_assertions)]
    let quiet = snapshot::stay_out_of_the_way();
    #[cfg(not(debug_assertions))]
    let quiet = false;
    app.setActivationPolicy(if quiet {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    });
    // Tool tips carry real information here, so they come sooner than usual.
    let delay: Retained<NSNumber> = NSNumber::new_i32(300);
    unsafe {
        NSUserDefaults::standardUserDefaults().registerDefaults(&NSDictionary::from_slices(
            &[ns_string!("NSInitialToolTipDelay")],
            &[&*delay as &AnyObject],
        ));
    }
    // One window per purpose, so no tab commands in the View menu.
    NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
    app.setMainMenu(Some(&views::main_menu(mtm)));
    if !quiet {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
    app.run();
}
