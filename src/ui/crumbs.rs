//! Where the user is, as a clickable path in the toolbar: project, then sprint.

use super::{Controller, widgets};
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSPoint, NSString};

impl Controller {
    pub(super) fn show_crumbs(&self) {
        let (project, sprint) = {
            let state = self.ivars().state.borrow();
            let project = state.projects.get(state.project).map(|p| p.name());
            (project, state.sprint.clone())
        };
        // Titles only: the path control stretches icons out of shape.
        let item = |title: &str| {
            let item = NSPathControlItem::new();
            item.setTitle(&NSString::from_str(title));
            item
        };
        if self.on_overview() {
            let path = &self.ui().path;
            path.setPathItems(&NSArray::from_retained_slice(&[item("Overview")]));
            return path.sizeToFit();
        }
        let items = [
            item(project.as_deref().unwrap_or("Beads Tasks")),
            item(sprint.as_deref().unwrap_or("All tasks")),
        ];
        let path = &self.ui().path;
        path.setPathItems(&NSArray::from_retained_slice(&items));
        path.sizeToFit();
    }

    /// The first crumb leads back to the project, the second switches sprints.
    pub(super) fn crumb_clicked(&self) {
        if self.on_overview() {
            return;
        }
        let path = &self.ui().path;
        let Some(clicked) = path.clickedPathItem() else {
            return;
        };
        let index = path.pathItems().iter().position(|i| i == clicked);
        match index {
            Some(0) => self.browse(None),
            Some(_) => {
                let menu = self.sprint_menu();
                let frame = path.bounds();
                let view: &NSView = path;
                menu.popUpMenuPositioningItem_atLocation_inView(
                    None,
                    NSPoint::new(frame.size.width / 2.0, frame.size.height),
                    Some(view),
                );
            }
            None => {}
        }
    }

    fn sprint_menu(&self) -> objc2::rc::Retained<NSMenu> {
        let (sprints, current) = {
            let state = self.ivars().state.borrow();
            let sprints = state.snapshot().map(|s| s.sprints()).unwrap_or_default();
            (sprints, state.sprint.clone())
        };
        let menu = NSMenu::new(self.mtm());
        let add = |title: &str, label: &str, on: bool| {
            let item = widgets::menu_item(title, sel!(browseSprint:), label, self);
            if on {
                item.setState(NSControlStateValueOn);
            }
            menu.addItem(&item);
        };
        add("All tasks", "", current.is_none());
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        for sprint in sprints {
            add(
                &format!("{}  {}/{}", sprint.label, sprint.done, sprint.total),
                &sprint.label,
                current.as_deref() == Some(sprint.label.as_str()),
            );
        }
        menu
    }

    /// Shows one sprint of the current project, or all of it.
    pub(super) fn browse(&self, sprint: Option<String>) {
        {
            let mut state = self.ivars().state.borrow_mut();
            state.overview = false;
            state.sprint = sprint;
            state.selected = None;
            state.picked.clear();
        }
        self.rebuild_sidebar();
        self.open_selection();
    }
}
