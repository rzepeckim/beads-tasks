//! Small builders over stock AppKit controls, shared by the header, the
//! inspector and the dialogs.

use super::Controller;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSString, ns_string};

pub fn pin(constraints: &[Retained<NSLayoutConstraint>]) {
    let refs: Vec<&NSLayoutConstraint> = constraints.iter().map(|c| &**c).collect();
    NSLayoutConstraint::activateConstraints(&NSArray::from_slice(&refs));
}

pub fn symbol(name: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
}

/// A symbol that keeps its colour inside menus and buttons.
pub fn tinted(name: &str, color: &NSColor) -> Option<Retained<NSImage>> {
    let configuration = NSImageSymbolConfiguration::configurationWithHierarchicalColor(color);
    symbol(name)?.imageWithSymbolConfiguration(&configuration)
}

pub fn label(text: &str, size: f64, color: &NSColor, c: &Controller) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(text), c.mtm());
    label.setFont(Some(&NSFont::systemFontOfSize(size)));
    label.setTextColor(Some(color));
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    shrinkable(&label);
    label
}

/// Selectable text that wraps to the width it is given.
pub fn paragraph(text: &str, c: &Controller) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), c.mtm());
    label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    label.setSelectable(true);
    shrinkable(&label);
    label
}

/// Long content must truncate or wrap instead of widening its pane.
pub fn shrinkable(view: &NSView) {
    view.setContentCompressionResistancePriority_forOrientation(
        250.0,
        NSLayoutConstraintOrientation::Horizontal,
    );
}

/// A button whose identifier is the command it runs.
pub fn button(
    title: &str,
    icon: Option<&str>,
    command: &str,
    c: &Controller,
) -> Retained<NSButton> {
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(c),
            Some(sel!(run:)),
            c.mtm(),
        )
    };
    button.setIdentifier(Some(&NSString::from_str(command)));
    button.setControlSize(NSControlSize::Small);
    if let Some(image) = icon.and_then(symbol) {
        button.setImage(Some(&image));
        button.setImagePosition(if title.is_empty() {
            NSCellImagePosition::ImageOnly
        } else {
            NSCellImagePosition::ImageLeading
        });
    }
    button
}

/// Borderless variant, for actions that should read as part of the text.
pub fn link(title: &str, icon: Option<&str>, command: &str, c: &Controller) -> Retained<NSButton> {
    let button = button(title, icon, command, c);
    button.setBordered(false);
    button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    shrinkable(&button);
    button
}

pub fn menu_item(title: &str, action: Sel, command: &str, c: &Controller) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(c.mtm()),
            &NSString::from_str(title),
            Some(action),
            ns_string!(""),
        )
    };
    unsafe {
        item.setTarget(Some(c));
        item.setRepresentedObject(Some(&NSString::from_str(command)));
    }
    item
}

pub fn row(views: &[&NSView], spacing: f64, c: &Controller) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), c.mtm());
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setAlignment(NSLayoutAttribute::CenterY);
    stack.setSpacing(spacing);
    stack
}

pub fn column(spacing: f64, c: &Controller) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::new(), c.mtm());
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(spacing);
    stack
}

/// Adds a view as wide as the column itself.
pub fn add_wide(column: &NSStackView, view: &NSView) {
    column.addArrangedSubview(view);
    pin(&[view
        .widthAnchor()
        .constraintEqualToAnchor(&column.widthAnchor())]);
}
