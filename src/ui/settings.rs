//! Preferences window (Cmd-,). Values live in the user defaults.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::*;

/// Stored inverted where the default is "on", so a missing key needs no setup.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// 0 system, 1 light, 2 dark.
    pub appearance: isize,
    /// Index into [`OPEN_WITH`].
    pub open_with: isize,
    pub overview: bool,
    pub highlight: bool,
    pub sprint_column: bool,
    pub auto_refresh: bool,
}

pub const OPEN_WITH: [crate::model::Filter; 3] = [
    crate::model::Filter::Queue,
    crate::model::Filter::All,
    crate::model::Filter::Done,
];

impl Settings {
    pub fn load() -> Self {
        let d = NSUserDefaults::standardUserDefaults();
        let off = |key: &str| d.boolForKey(&NSString::from_str(key));
        let number = |key: &str| d.integerForKey(&NSString::from_str(key));
        Settings {
            appearance: number("appearance").clamp(0, 2),
            open_with: number("openWith").clamp(0, 2),
            overview: !off("hideOverview"),
            highlight: !off("noHighlight"),
            sprint_column: !off("hideSprintColumn"),
            auto_refresh: !off("noAutoRefresh"),
        }
    }

    fn save(&self) {
        let d = NSUserDefaults::standardUserDefaults();
        let flag = |key: &str, value: bool| d.setBool_forKey(value, &NSString::from_str(key));
        let number = |key: &str, value: isize| d.setInteger_forKey(value, &NSString::from_str(key));
        number("appearance", self.appearance);
        number("openWith", self.open_with);
        flag("hideOverview", !self.overview);
        flag("noHighlight", !self.highlight);
        flag("hideSprintColumn", !self.sprint_column);
        flag("noAutoRefresh", !self.auto_refresh);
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

pub struct SettingsWindow {
    pub window: Retained<NSWindow>,
    appearance: Retained<NSPopUpButton>,
    open_with: Retained<NSPopUpButton>,
    overview: Retained<NSButton>,
    highlight: Retained<NSButton>,
    sprint_column: Retained<NSButton>,
    auto_refresh: Retained<NSButton>,
}

impl SettingsWindow {
    /// Every control sends `settingsChanged:` to `target`.
    pub fn new(current: Settings, target: &AnyObject, mtm: MainThreadMarker) -> Self {
        let action = sel!(settingsChanged:);
        let popup = |titles: &[&str], selected: isize| {
            let popup = NSPopUpButton::new(mtm);
            for title in titles {
                popup.addItemWithTitle(&NSString::from_str(title));
            }
            popup.selectItemAtIndex(selected);
            unsafe {
                popup.setTarget(Some(target));
                popup.setAction(Some(action));
            }
            popup
        };
        let checkbox = |title: &str, on: bool| {
            let button = unsafe {
                NSButton::checkboxWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(target),
                    Some(action),
                    mtm,
                )
            };
            button.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            button
        };
        let label = |text: &str| NSTextField::labelWithString(&NSString::from_str(text), mtm);

        let appearance = popup(&["System", "Light", "Dark"], current.appearance);
        let titles: Vec<&str> = OPEN_WITH.iter().map(|f| f.title()).collect();
        let open_with = popup(&titles, current.open_with);
        let overview = checkbox("Summary above the list", current.overview);
        let highlight = checkbox("Highlight tasks in progress", current.highlight);
        let sprint_column = checkbox("Sprint column", current.sprint_column);
        let auto_refresh = checkbox("Refresh automatically on changes", current.auto_refresh);

        let rows: [[&NSView; 2]; 6] = [
            [&label("Appearance:"), &appearance],
            [&label("Projects open in:"), &open_with],
            [&label("Show:"), &overview],
            [&label(""), &highlight],
            [&label(""), &sprint_column],
            [&label("Data:"), &auto_refresh],
        ];
        let rows: Vec<_> = rows.iter().map(|row| NSArray::from_slice(row)).collect();
        let grid = NSGridView::gridViewWithViews(&NSArray::from_retained_slice(&rows), mtm);
        grid.setRowSpacing(10.0);
        grid.setColumnSpacing(8.0);
        grid.columnAtIndex(0)
            .setXPlacement(NSGridCellPlacement::Trailing);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        grid.setTranslatesAutoresizingMaskIntoConstraints(false);

        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(480.0, 230.0));
        // SAFETY: kept alive by `SettingsWindow`, so it must not release itself.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("Settings"));
        let content = window.contentView().expect("content view");
        content.addSubview(&grid);
        NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
            grid.centerXAnchor()
                .constraintEqualToAnchor(&content.centerXAnchor()),
            grid.centerYAnchor()
                .constraintEqualToAnchor(&content.centerYAnchor()),
        ]));
        window.center();

        SettingsWindow {
            window,
            appearance,
            open_with,
            overview,
            highlight,
            sprint_column,
            auto_refresh,
        }
    }

    /// Reads the controls, stores the result and returns it.
    pub fn commit(&self) -> Settings {
        let on = |button: &NSButton| button.state() == NSControlStateValueOn;
        let settings = Settings {
            appearance: self.appearance.indexOfSelectedItem(),
            open_with: self.open_with.indexOfSelectedItem(),
            overview: on(&self.overview),
            highlight: on(&self.highlight),
            sprint_column: on(&self.sprint_column),
            auto_refresh: on(&self.auto_refresh),
        };
        settings.save();
        settings
    }
}
