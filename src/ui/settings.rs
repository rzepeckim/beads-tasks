//! Settings window (Cmd-,): one pane per toolbar icon, as in the apps that
//! come with macOS. Every change applies at once and is kept in the user
//! defaults.

use super::views::COLUMNS;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::path::{Path, PathBuf};

/// Stored inverted where the default is "on", so a missing key needs no setup.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// 0 system, 1 light, 2 dark.
    pub appearance: isize,
    /// Index into [`OPEN_WITH`].
    pub open_with: isize,
    /// Index into [`ROW_HEIGHTS`].
    pub rows: isize,
    /// Index into [`DETAILS`].
    pub details: isize,
    pub overview: bool,
    pub highlight: bool,
    pub auto_refresh: bool,
    pub badge: bool,
    pub confirm_bulk: bool,
}

pub const OPEN_WITH: [crate::model::Filter; 3] = [
    crate::model::Filter::Queue,
    crate::model::Filter::All,
    crate::model::Filter::Done,
];

/// The first one is the default.
pub const ROW_HEIGHTS: [(&str, f64); 3] = [("Regular", 24.0), ("Compact", 20.0), ("Roomy", 30.0)];

/// When the details panel is shown. The first one is the default.
const DETAILS: [&str; 3] = ["While a task is selected", "Always", "Only when I open it"];
pub const DETAILS_AUTO: isize = 0;
pub const DETAILS_ALWAYS: isize = 1;
pub const DETAILS_MANUAL: isize = 2;

/// Set by the "do not ask again" box of the question as well.
pub const SKIP_BULK_KEY: &str = "skipBulkConfirm";
pub const HIDDEN_KEY: &str = "hiddenColumns";
const BD_KEY: &str = "bdPath";

/// Everything "Restore Defaults" forgets. The project list is not a setting.
const KEYS: [&str; 11] = [
    "appearance",
    "openWith",
    "rowHeight",
    "detailsPanel",
    "hideOverview",
    "noHighlight",
    "noAutoRefresh",
    "noBadge",
    SKIP_BULK_KEY,
    HIDDEN_KEY,
    BD_KEY,
];

impl Settings {
    pub fn load() -> Self {
        let d = NSUserDefaults::standardUserDefaults();
        let off = |key: &str| d.boolForKey(&NSString::from_str(key));
        let number = |key: &str| d.integerForKey(&NSString::from_str(key));
        Settings {
            appearance: number("appearance").clamp(0, 2),
            open_with: number("openWith").clamp(0, 2),
            rows: number("rowHeight").clamp(0, 2),
            details: number("detailsPanel").clamp(DETAILS_AUTO, DETAILS_MANUAL),
            overview: !off("hideOverview"),
            highlight: !off("noHighlight"),
            auto_refresh: !off("noAutoRefresh"),
            badge: !off("noBadge"),
            confirm_bulk: !off(SKIP_BULK_KEY),
        }
    }

    pub fn save(&self) {
        let d = NSUserDefaults::standardUserDefaults();
        let flag = |key: &str, value: bool| d.setBool_forKey(value, &NSString::from_str(key));
        let number = |key: &str, value: isize| d.setInteger_forKey(value, &NSString::from_str(key));
        number("appearance", self.appearance);
        number("openWith", self.open_with);
        number("rowHeight", self.rows);
        number("detailsPanel", self.details);
        flag("hideOverview", !self.overview);
        flag("noHighlight", !self.highlight);
        flag("noAutoRefresh", !self.auto_refresh);
        flag("noBadge", !self.badge);
        flag(SKIP_BULK_KEY, !self.confirm_bulk);
    }

    pub fn forget() {
        let d = NSUserDefaults::standardUserDefaults();
        for key in KEYS {
            d.removeObjectForKey(&NSString::from_str(key));
        }
    }

    pub fn row_height(&self) -> f64 {
        ROW_HEIGHTS[self.rows as usize].1
    }

    pub fn apply_appearance(&self, app: &NSApplication) {
        let name = unsafe {
            match self.appearance {
                1 => Some(NSAppearanceNameAqua),
                2 => Some(NSAppearanceNameDarkAqua),
                _ => None,
            }
        };
        let appearance = name.and_then(NSAppearance::appearanceNamed);
        app.setAppearance(appearance.as_deref());
    }
}

/// The `bd` picked by the user, if any.
pub fn chosen_bd() -> Option<PathBuf> {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(BD_KEY))
        .map(|path| PathBuf::from(path.to_string()))
}

pub fn choose_bd(path: Option<&Path>) {
    let d = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str(BD_KEY);
    match path {
        Some(path) => {
            let path = NSString::from_str(&path.to_string_lossy());
            unsafe { d.setObject_forKey(Some(&path), &key) };
        }
        None => d.removeObjectForKey(&key),
    }
}

/// Makes the controls of a pane; all of them report to one target.
struct Maker<'a> {
    target: &'a AnyObject,
    mtm: MainThreadMarker,
}

impl Maker<'_> {
    fn popup(&self, titles: &[&str]) -> Retained<NSPopUpButton> {
        let popup = NSPopUpButton::new(self.mtm);
        for title in titles {
            popup.addItemWithTitle(&NSString::from_str(title));
        }
        unsafe {
            popup.setTarget(Some(self.target));
            popup.setAction(Some(sel!(settingsChanged:)));
        }
        popup
    }

    fn checkbox(&self, title: &str, action: Sel) -> Retained<NSButton> {
        unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(title),
                Some(self.target),
                Some(action),
                self.mtm,
            )
        }
    }

    fn button(&self, title: &str, action: Sel) -> Retained<NSButton> {
        unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(self.target),
                Some(action),
                self.mtm,
            )
        }
    }

    fn label(&self, text: &str) -> Retained<NSTextField> {
        NSTextField::labelWithString(&NSString::from_str(text), self.mtm)
    }

    /// Small explanation under a control.
    fn note(&self, text: &str) -> Retained<NSTextField> {
        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(text), self.mtm);
        note.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        note.setSelectable(false);
        note.setPreferredMaxLayoutWidth(NOTE_WIDTH);
        note
    }

    fn stack(
        &self,
        views: &[&NSView],
        orientation: NSUserInterfaceLayoutOrientation,
    ) -> Retained<NSStackView> {
        let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), self.mtm);
        stack.setOrientation(orientation);
        let vertical = orientation == NSUserInterfaceLayoutOrientation::Vertical;
        stack.setAlignment(if vertical {
            NSLayoutAttribute::Leading
        } else {
            NSLayoutAttribute::FirstBaseline
        });
        stack.setSpacing(if vertical { 4.0 } else { 8.0 });
        stack
    }

    /// One pane: right aligned labels next to their controls.
    fn pane(&self, title: &str, icon: &str, rows: &[(&str, &NSView)]) -> Retained<NSTabViewItem> {
        let grid = NSGridView::gridViewWithNumberOfColumns_rows(2, 0, self.mtm);
        for (name, control) in rows {
            let label = self.label(name);
            let views: [&NSView; 2] = [&label, control];
            grid.addRowWithViews(&NSArray::from_slice(&views));
        }
        grid.setRowSpacing(14.0);
        grid.setColumnSpacing(8.0);
        grid.columnAtIndex(0)
            .setXPlacement(NSGridCellPlacement::Trailing);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        grid.setTranslatesAutoresizingMaskIntoConstraints(false);

        let view = NSView::new(self.mtm);
        view.addSubview(&grid);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            view.widthAnchor().constraintEqualToConstant(PANE_WIDTH),
            grid.centerXAnchor()
                .constraintEqualToAnchor(&view.centerXAnchor()),
            grid.topAnchor()
                .constraintEqualToAnchor_constant(&view.topAnchor(), 24.0),
            view.bottomAnchor()
                .constraintEqualToAnchor_constant(&grid.bottomAnchor(), 24.0),
        ]));
        let controller = NSViewController::new(self.mtm);
        controller.setView(&view);
        controller.setTitle(Some(&NSString::from_str(title)));
        // The window follows this size when the pane is selected.
        controller.setPreferredContentSize(view.fittingSize());

        let item = NSTabViewItem::tabViewItemWithViewController(&controller);
        item.setLabel(&NSString::from_str(title));
        item.setImage(super::widgets::symbol(icon).as_deref());
        item
    }
}

const PANE_WIDTH: f64 = 560.0;
const NOTE_WIDTH: f64 = 320.0;

pub struct SettingsWindow {
    pub window: Retained<NSWindow>,
    #[cfg(debug_assertions)]
    pub tabs: Retained<NSTabViewController>,
    appearance: Retained<NSPopUpButton>,
    open_with: Retained<NSPopUpButton>,
    rows: Retained<NSPopUpButton>,
    details: Retained<NSPopUpButton>,
    overview: Retained<NSButton>,
    highlight: Retained<NSButton>,
    auto_refresh: Retained<NSButton>,
    badge: Retained<NSButton>,
    confirm_bulk: Retained<NSButton>,
    columns: Vec<Retained<NSButton>>,
    bd: Retained<NSTextField>,
    automatic: Retained<NSButton>,
}

impl SettingsWindow {
    pub fn new(target: &AnyObject, mtm: MainThreadMarker) -> Self {
        let make = Maker { target, mtm };
        let vertical = NSUserInterfaceLayoutOrientation::Vertical;
        let horizontal = NSUserInterfaceLayoutOrientation::Horizontal;
        let changed = sel!(settingsChanged:);

        let appearance = make.popup(&["System", "Light", "Dark"]);
        let titles: Vec<&str> = OPEN_WITH.iter().map(|f| f.title()).collect();
        let open_with = make.popup(&titles);
        let details = make.popup(&DETAILS);
        let badge = make.checkbox("Show the number of running tasks", changed);
        let auto_refresh = make.checkbox("Refresh when bd changes a project", changed);
        let general = make.pane(
            "General",
            "gearshape",
            &[
                ("Appearance:", &appearance),
                ("Projects open in:", &open_with),
                ("Details panel:", &details),
                ("Dock icon:", &badge),
                ("Data:", &auto_refresh),
            ],
        );

        let rows = make.popup(&ROW_HEIGHTS.map(|(name, _)| name));
        let overview = make.checkbox("Progress bar above the list", changed);
        let highlight = make.checkbox("Highlight tasks in progress", changed);
        let columns: Vec<Retained<NSButton>> = COLUMNS
            .iter()
            .filter(|(id, ..)| *id != "title")
            .map(|&(id, title, ..)| {
                // The header shortens some names to save width.
                let title = match id {
                    "status" => "Status icon",
                    "priority" => "Priority",
                    "started" => "Started",
                    _ => title,
                };
                let button = make.checkbox(title, sel!(settingsColumn:));
                button.setIdentifier(Some(&NSString::from_str(id)));
                button
            })
            .collect();
        let (left, right) = columns.split_at(columns.len().div_ceil(2));
        let half = |list: &[Retained<NSButton>]| {
            let views: Vec<&NSView> = list.iter().map(|b| -> &NSView { b }).collect();
            let stack = make.stack(&views, vertical);
            stack.setSpacing(6.0);
            stack
        };
        let both = make.stack(&[&half(left), &half(right)], horizontal);
        both.setAlignment(NSLayoutAttribute::Top);
        both.setSpacing(32.0);
        let shown = make.stack(&[&overview, &highlight], vertical);
        shown.setSpacing(6.0);
        let list = make.pane(
            "List",
            "list.bullet",
            &[
                ("Row height:", &rows),
                ("Show:", &shown),
                ("Columns:", &both),
            ],
        );

        let confirm_bulk = make.checkbox("Ask before changing several tasks", changed);
        let editing = make.pane(
            "Editing",
            "pencil",
            &[
                ("Confirm:", &confirm_bulk),
                (
                    "Activity log:",
                    &make.button("Show in Finder", sel!(revealLog:)),
                ),
            ],
        );

        let bd = make.note("Looking for bd…");
        bd.setSelectable(true);
        let automatic = make.button("Find Automatically", sel!(automaticBd:));
        let choose = make.button("Choose…", sel!(chooseBd:));
        let buttons = make.stack(&[&choose, &automatic], horizontal);
        let advanced = make.pane(
            "Advanced",
            "gearshape.2",
            &[
                ("bd command:", &make.stack(&[&buttons, &bd], vertical)),
                (
                    "Settings:",
                    &make.button("Restore Defaults", sel!(restoreSettings:)),
                ),
            ],
        );

        let tabs = NSTabViewController::new(mtm);
        tabs.setTabStyle(NSTabViewControllerTabStyle::Toolbar);
        for item in [&general, &list, &editing, &advanced] {
            tabs.addTabViewItem(item);
        }
        let window = NSWindow::windowWithContentViewController(&tabs);
        // SAFETY: kept alive by `SettingsWindow`, so it must not release itself.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setStyleMask(NSWindowStyleMask::Titled | NSWindowStyleMask::Closable);
        window.setToolbarStyle(NSWindowToolbarStyle::Preference);
        window.center();

        SettingsWindow {
            window,
            #[cfg(debug_assertions)]
            tabs,
            appearance,
            open_with,
            rows,
            details,
            overview,
            highlight,
            auto_refresh,
            badge,
            confirm_bulk,
            columns,
            bd,
            automatic,
        }
    }

    /// Puts the stored values into the controls. Columns and the bulk question
    /// can also change outside this window.
    pub fn show(&self, settings: &Settings, hidden: &[String]) {
        let set = |button: &NSButton, on: bool| {
            button.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        };
        self.appearance.selectItemAtIndex(settings.appearance);
        self.open_with.selectItemAtIndex(settings.open_with);
        self.rows.selectItemAtIndex(settings.rows);
        self.details.selectItemAtIndex(settings.details);
        set(&self.overview, settings.overview);
        set(&self.highlight, settings.highlight);
        set(&self.auto_refresh, settings.auto_refresh);
        set(&self.badge, settings.badge);
        set(&self.confirm_bulk, settings.confirm_bulk);
        for button in &self.columns {
            let id = button.identifier().map(|i| i.to_string());
            set(button, !id.is_some_and(|id| hidden.contains(&id)));
        }
        self.automatic.setEnabled(chosen_bd().is_some());
    }

    pub fn show_bd(&self, text: &str) {
        self.bd.setStringValue(&NSString::from_str(text));
    }

    /// Reads the controls, stores the result and returns it.
    pub fn commit(&self) -> Settings {
        let on = |button: &NSButton| button.state() == NSControlStateValueOn;
        let settings = Settings {
            appearance: self.appearance.indexOfSelectedItem(),
            open_with: self.open_with.indexOfSelectedItem(),
            rows: self.rows.indexOfSelectedItem(),
            details: self.details.indexOfSelectedItem(),
            overview: on(&self.overview),
            highlight: on(&self.highlight),
            auto_refresh: on(&self.auto_refresh),
            badge: on(&self.badge),
            confirm_bulk: on(&self.confirm_bulk),
        };
        settings.save();
        settings
    }
}
