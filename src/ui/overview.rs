//! The start page: one native table over all projects with what runs now, the
//! state of every project and what was finished last.

use super::header::{self, Bar};
use super::table::TaskTable;
use super::{Controller, State, choices, detail, views, widgets, with_controller};
use crate::nav::Place;
use crate::overview::{self, Line, Source, Summary, Task};
use crate::time;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::{Cell, OnceCell, RefCell};

const HEADING: f64 = 38.0;
const ROW: f64 = 46.0;
/// The bars of all projects start and end at the same place.
const BAR: f64 = 0.4;
const TRAILING: f64 = 92.0;

struct Views {
    scroll: Retained<NSScrollView>,
    table: Retained<NSTableView>,
}

#[derive(Default)]
pub struct Data {
    views: OnceCell<Views>,
    lines: RefCell<Vec<Line>>,
    /// Set while rows are reloaded, to ignore the resulting notifications.
    reloading: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and there is no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Data]
    pub struct Overview;

    unsafe impl NSObjectProtocol for Overview {}

    unsafe impl NSControlTextEditingDelegate for Overview {}

    unsafe impl NSTableViewDataSource for Overview {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _: &NSTableView) -> NSInteger {
            self.ivars().lines.borrow().len() as NSInteger
        }
    }

    unsafe impl NSTableViewDelegate for Overview {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn cell(
            &self,
            _: &NSTableView,
            _: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            self.line(row).map(|line| self.make_cell(&line))
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height(&self, _: &NSTableView, row: NSInteger) -> f64 {
            match self.line(row) {
                Some(Line::Heading(..)) => HEADING,
                _ => ROW,
            }
        }

        #[unsafe(method(tableView:isGroupRow:))]
        fn is_group(&self, _: &NSTableView, row: NSInteger) -> bool {
            matches!(self.line(row), Some(Line::Heading(..)))
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select(&self, _: &NSTableView, row: NSInteger) -> bool {
            self.line(row).is_some_and(|line| line.key().is_some())
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection(&self, _: &NSNotification) {
            if !self.ivars().reloading.get() {
                with_controller(|c| c.overview_picked());
            }
        }
    }

    impl Overview {
        /// A project opens at once, a task only shows its details.
        #[unsafe(method(clicked:))]
        fn clicked(&self, _: Option<&AnyObject>) {
            match self.line(self.table().clickedRow()) {
                Some(line @ Line::Project(_)) => with_controller(|c| c.open_line(&line)),
                Some(Line::Running(_) | Line::Finished(_)) => {
                    with_controller(|c| c.reveal_details());
                }
                _ => {}
            }
        }

        #[unsafe(method(doubleClicked:))]
        fn double_clicked(&self, _: Option<&AnyObject>) {
            // The first click has already opened a project.
            if let Some(line @ (Line::Running(_) | Line::Finished(_))) =
                self.line(self.table().clickedRow())
            {
                with_controller(|c| c.open_line(&line));
            }
        }

        /// A colour of a bar opens the project with the tasks it counts.
        #[unsafe(method(partClicked:))]
        fn part_clicked(&self, bar: &Bar) {
            let line = self.line(self.table().rowForView(bar));
            if let (Some(line), Some(command)) = (line, bar.identifier()) {
                with_controller(|c| {
                    c.open_line(&line);
                    c.perform(&command.to_string(), &[]);
                });
            }
        }
    }
);

impl Overview {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Data::default());
        // SAFETY: plain NSObject init.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.build();
        this
    }

    fn views(&self) -> &Views {
        self.ivars().views.get().expect("built in new")
    }

    pub fn view(&self) -> &NSView {
        &self.views().scroll
    }

    pub fn table(&self) -> &NSTableView {
        &self.views().table
    }

    fn build(&self) {
        let mtm = self.mtm();
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 400.0));
        let table = TaskTable::new(frame, sel!(openLine:), mtm).into_super();
        let column =
            NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("line"));
        column.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
        column.setWidth(560.0);
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Inset);
        table.setFloatsGroupRows(false);
        table.setIntercellSpacing(NSSize::new(0.0, 0.0));
        table.setColumnAutoresizingStyle(
            NSTableViewColumnAutoresizingStyle::UniformColumnAutoresizingStyle,
        );
        // SAFETY: the delegate and target live as long as the window.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setAction(Some(sel!(clicked:)));
            table.setDoubleAction(Some(sel!(doubleClicked:)));
        }
        let scroll = views::scroll_around(&table, mtm);
        let _ = self.ivars().views.set(Views { scroll, table });
    }

    fn line(&self, row: isize) -> Option<Line> {
        let row = usize::try_from(row).ok()?;
        self.ivars().lines.borrow().get(row).cloned()
    }

    fn make_cell(&self, line: &Line) -> Retained<NSView> {
        match line {
            Line::Heading(title, count) => self.heading(title, *count),
            Line::Idle => self.idle(),
            Line::Running(task) => self.running(task),
            Line::Project(summary) => self.project(summary),
            Line::Finished(task) => self.finished(task),
        }
    }

    pub fn selected(&self) -> Option<Line> {
        self.line(self.table().selectedRow())
    }

    /// Replaces the lines. The selection follows its task or project, and rows
    /// that look the same are left alone. `picked` is the task in the inspector.
    fn show(&self, lines: Vec<Line>, picked: Option<(usize, &str)>) {
        let table = self.table();
        let before = self.selected();
        let wanted = match (picked, before.as_ref().and_then(Line::key)) {
            (Some((project, id)), _) => Some((project, Some(id))),
            (None, Some((project, None))) => Some((project, None)),
            _ => None,
        };
        let row = wanted.and_then(|key| lines.iter().position(|l| l.key() == Some(key)));
        let old = self.ivars().lines.replace(lines);
        let new = self.ivars().lines.borrow().clone();

        self.ivars().reloading.set(true);
        table.sizeLastColumnToFit();
        let same_kinds = old.len() == new.len()
            && old
                .iter()
                .zip(&new)
                .all(|(a, b)| std::mem::discriminant(a) == std::mem::discriminant(b));
        if same_kinds {
            let changed = NSMutableIndexSet::new();
            for (row, _) in old
                .iter()
                .zip(&new)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
            {
                changed.addIndex(row);
            }
            if changed.count() > 0 {
                let column = NSIndexSet::indexSetWithIndex(0);
                table.reloadDataForRowIndexes_columnIndexes(&changed, &column);
            }
        } else {
            table.reloadData();
        }
        if usize::try_from(table.selectedRow()).ok() != row {
            let index = row.map_or_else(NSIndexSet::new, NSIndexSet::indexSetWithIndex);
            table.selectRowIndexes_byExtendingSelection(&index, false);
        }
        self.ivars().reloading.set(false);
    }

    fn label(&self, text: &str, size: f64, color: &NSColor) -> Retained<NSTextField> {
        let label = NSTextField::labelWithString(&NSString::from_str(text), self.mtm());
        label.setFont(Some(&NSFont::systemFontOfSize(size)));
        label.setTextColor(Some(color));
        label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        label.setAllowsExpansionToolTips(true);
        widgets::shrinkable(&label);
        label
    }

    /// A short text at the right edge, never shortened itself.
    fn trailing(&self, text: &str, size: f64, color: &NSColor) -> Retained<NSTextField> {
        let label = self.label(text, size, color);
        label.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
            size, 0.0,
        )));
        label.setAlignment(NSTextAlignment::Right);
        label.setContentCompressionResistancePriority_forOrientation(
            751.0,
            NSLayoutConstraintOrientation::Horizontal,
        );
        label
    }

    /// A cell around `children`, which bring their own constraints. The views
    /// are direct children, so AppKit recolours them on a selected row.
    fn cell_with(&self, children: &[&NSView]) -> Retained<NSTableCellView> {
        let cell = NSTableCellView::new(self.mtm());
        for child in children {
            child.setTranslatesAutoresizingMaskIntoConstraints(false);
            cell.addSubview(child);
        }
        cell
    }

    fn heading(&self, title: &str, count: Option<usize>) -> Retained<NSView> {
        let name = self.label(title, 13.0, &NSColor::labelColor());
        name.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
        let count = count.map_or_else(String::new, |c| c.to_string());
        let count = self.label(&count, 13.0, &NSColor::secondaryLabelColor());
        let cell = self.cell_with(&[&name, &count]);
        widgets::pin(&[
            name.leadingAnchor()
                .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 4.0),
            name.bottomAnchor()
                .constraintEqualToAnchor_constant(&cell.bottomAnchor(), -6.0),
            count
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&name.trailingAnchor(), 6.0),
            count
                .firstBaselineAnchor()
                .constraintEqualToAnchor(&name.firstBaselineAnchor()),
        ]);
        cell.into_super()
    }

    fn idle(&self) -> Retained<NSView> {
        let text = self.label("Nothing in progress", 13.0, &NSColor::secondaryLabelColor());
        let cell = self.cell_with(&[&text]);
        widgets::pin(&[
            text.leadingAnchor()
                .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 4.0),
            text.centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor()),
        ]);
        cell.into_super()
    }

    /// Icon, two lines of text and room for `beside` at the right.
    fn entry(
        &self,
        icon: (&str, &NSColor),
        title: &str,
        below: &str,
        beside: &[&NSView],
    ) -> (
        Retained<NSTableCellView>,
        Retained<NSTextField>,
        Retained<NSTextField>,
    ) {
        let image = NSImageView::new(self.mtm());
        image.setImage(widgets::symbol(icon.0).as_deref());
        image.setContentTintColor(Some(icon.1));
        let title = self.label(title, 13.0, &NSColor::labelColor());
        let below = self.label(below, 11.0, &NSColor::secondaryLabelColor());
        let mut children: Vec<&NSView> = vec![&image, &title, &below];
        children.extend(beside);
        let cell = self.cell_with(&children);
        // SAFETY: both are subviews of the cell.
        unsafe {
            cell.setTextField(Some(&title));
            cell.setImageView(Some(&image));
        }
        widgets::pin(&[
            image
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 4.0),
            image
                .centerYAnchor()
                .constraintEqualToAnchor(&title.centerYAnchor()),
            image.widthAnchor().constraintEqualToConstant(18.0),
            title
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&image.trailingAnchor(), 7.0),
            title
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&cell.centerYAnchor(), 1.0),
            below
                .leadingAnchor()
                .constraintEqualToAnchor(&title.leadingAnchor()),
            below
                .topAnchor()
                .constraintEqualToAnchor_constant(&title.bottomAnchor(), 2.0),
        ]);
        (cell, title, below)
    }

    /// Where a task belongs and who has it.
    fn origin(task: &Task) -> String {
        [&task.project_name, &task.assignee, &task.id]
            .into_iter()
            .filter(|part| !part.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · ")
    }

    fn running(&self, task: &Task) -> Retained<NSView> {
        let elapsed = task.elapsed.as_deref().unwrap_or("");
        let time = self.trailing(elapsed, 13.0, &NSColor::labelColor());
        if !task.started_at.is_empty() {
            let tip = format!("Since {}", detail::date_time(&task.started_at));
            time.setToolTip(Some(&NSString::from_str(&tip)));
        }
        let (icon, color) = choices::status_icon("in_progress", false);
        let (cell, title, below) =
            self.entry((icon, &color), &task.title, &Self::origin(task), &[&time]);
        widgets::pin(&[
            time.trailingAnchor()
                .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
            time.centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor()),
            title
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&time.leadingAnchor(), -12.0),
            below
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&time.leadingAnchor(), -12.0),
        ]);
        cell.into_super()
    }

    fn finished(&self, task: &Task) -> Retained<NSView> {
        let when = self.trailing(&task.finished, 13.0, &NSColor::labelColor());
        when.setToolTip(Some(&NSString::from_str(&detail::date_time(
            &task.closed_at,
        ))));
        let took = task
            .elapsed
            .as_ref()
            .map_or_else(String::new, |time| format!("took {time}"));
        let took = self.trailing(&took, 11.0, &NSColor::secondaryLabelColor());
        let (icon, color) = choices::status_icon("closed", false);
        let (cell, title, below) = self.entry(
            (icon, &color),
            &task.title,
            &Self::origin(task),
            &[&when, &took],
        );
        widgets::pin(&[
            when.trailingAnchor()
                .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
            when.firstBaselineAnchor()
                .constraintEqualToAnchor(&title.firstBaselineAnchor()),
            took.trailingAnchor()
                .constraintEqualToAnchor(&when.trailingAnchor()),
            took.firstBaselineAnchor()
                .constraintEqualToAnchor(&below.firstBaselineAnchor()),
            title
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&when.leadingAnchor(), -12.0),
            below
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&took.leadingAnchor(), -12.0),
        ]);
        cell.into_super()
    }

    fn project(&self, summary: &Summary) -> Retained<NSView> {
        let bar = Bar::new(self.mtm());
        if let Some(figures) = &summary.figures {
            header::fill(&bar, figures);
        }
        bar.setHidden(summary.figures.is_none());
        // SAFETY: this object outlives its rows and answers `partClicked:`.
        unsafe {
            bar.setTarget(Some(self));
            bar.setAction(Some(sel!(partClicked:)));
        }
        let changed = self.trailing(&summary.changed, 13.0, &NSColor::secondaryLabelColor());
        if let Some(at) = summary.changed_at {
            let tip = format!("Last change {}", detail::date_time(&time::format(at)));
            changed.setToolTip(Some(&NSString::from_str(&tip)));
        }
        let secondary = NSColor::secondaryLabelColor();
        let (icon, below) = match &summary.error {
            Some(error) => (
                "exclamationmark.triangle",
                error.lines().next().unwrap_or("").to_string(),
            ),
            None => ("folder", summary.counts()),
        };
        let (cell, title, below) =
            self.entry((icon, &secondary), &summary.name, &below, &[&bar, &changed]);
        if let Some(error) = &summary.error {
            cell.setToolTip(Some(&NSString::from_str(error)));
        }
        widgets::pin(&[
            changed
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -4.0),
            changed
                .centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor()),
            changed.widthAnchor().constraintEqualToConstant(TRAILING),
            bar.trailingAnchor()
                .constraintEqualToAnchor_constant(&changed.leadingAnchor(), -8.0),
            bar.centerYAnchor()
                .constraintEqualToAnchor(&cell.centerYAnchor()),
            bar.widthAnchor()
                .constraintEqualToAnchor_multiplier(&cell.widthAnchor(), BAR),
            title
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&bar.leadingAnchor(), -12.0),
            below
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&bar.leadingAnchor(), -12.0),
        ]);
        cell.into_super()
    }
}

impl State {
    /// Makes `index` the current project. Filters belong to the one before.
    fn enter(&mut self, index: usize) {
        if self.project != index {
            self.project = index;
            self.sprint = None;
            self.clear_filters();
        }
    }
}

impl Controller {
    pub(super) fn on_overview(&self) -> bool {
        self.ivars().state.borrow().overview
    }

    /// The table in view: the start page or the tasks of a project.
    pub(super) fn active_table(&self) -> &NSTableView {
        if self.on_overview() {
            self.ui().overview.table()
        } else {
            &self.ui().table
        }
    }

    pub(super) fn focus_table(&self) {
        self.ui()
            .window
            .makeFirstResponder(Some(self.active_table()));
    }

    pub(super) fn show_overview(&self) {
        {
            let mut state = self.ivars().state.borrow_mut();
            if state.projects.is_empty() {
                return;
            }
            state.overview = true;
            state.selected = None;
            state.picked.clear();
        }
        self.rebuild_sidebar();
        self.show_issues();
    }

    /// Back to the current project, for everything that works on its list.
    pub(super) fn leave_overview(&self) {
        let left = std::mem::take(&mut self.ivars().state.borrow_mut().overview);
        if left {
            self.rebuild_sidebar();
        }
    }

    pub(super) fn fill_overview(&self) {
        let state = self.ivars().state.borrow();
        let sources: Vec<Source> = state
            .projects
            .iter()
            .map(|p| Source {
                name: p.name(),
                snapshot: p.snapshot.as_ref(),
                error: p.error.as_deref(),
            })
            .collect();
        let lines = overview::lines(&sources, time::now());
        let picked = state.selected.clone().map(|id| (state.project, id));
        drop(state);
        let picked = picked.as_ref().map(|(project, id)| (*project, id.as_str()));
        self.ui().overview.show(lines, picked);
    }

    #[cfg(debug_assertions)]
    pub(super) fn pick_in_overview(&self, id: &str) {
        let overview = &self.ui().overview;
        let row = overview
            .ivars()
            .lines
            .borrow()
            .iter()
            .position(|line| line.key().is_some_and(|key| key.1 == Some(id)));
        if let Some(row) = row {
            overview
                .table()
                .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
        }
    }

    /// The project of the selected row becomes the current one, so the
    /// inspector and every command work as they do inside the project.
    fn overview_picked(&self) {
        let line = self.ui().overview.selected();
        {
            let mut state = self.ivars().state.borrow_mut();
            let key = line.as_ref().and_then(Line::key);
            if let Some((project, _)) = key {
                state.enter(project);
            }
            state.selected = key.and_then(|(_, id)| id).map(String::from);
            state.picked = state.selected.iter().cloned().collect();
        }
        self.show_detail();
        self.reveal_details();
    }

    /// Goes to the project of a line, and to the task if it is one.
    fn open_line(&self, line: &Line) {
        let Some((project, id)) = line.key() else {
            return;
        };
        self.ivars().state.borrow_mut().enter(project);
        match id {
            Some(id) => {
                self.leave_overview();
                self.open_issue(id);
            }
            None => self.browse(None),
        }
        self.focus_table();
    }

    pub(super) fn open_selected_line(&self) {
        if self.on_overview()
            && let Some(line) = self.ui().overview.selected()
        {
            self.open_line(&line);
        }
    }

    /// The start page and a project entered from it are places to go back to.
    pub(super) fn current_place(&self) -> Option<Place> {
        let state = self.ivars().state.borrow();
        if state.overview {
            return Some(Place::overview());
        }
        let project = state.projects.get(state.project)?.path.clone();
        match &state.selected {
            Some(id) => Some(Place {
                project,
                id: id.clone(),
            }),
            None if state.trail.at_overview() => Some(Place {
                project,
                id: String::new(),
            }),
            None => None,
        }
    }
}
