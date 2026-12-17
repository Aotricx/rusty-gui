//! Read-only AppKit bridge for layout-derived accessibility snapshots.
use super::{macos::*, macos_input::screen_rect};
use crate::window::{AccessibilityNode, AccessibilityTree, Role};
use std::ffi::c_void;

/// Native role identifier for the semantic information available from layout.
pub fn native_role(role: Role) -> &'static str {
    match role {
        Role::Text => "AXStaticText",
        Role::Control => "AXUnknown",
        Role::Container | Role::Surface | Role::Overlay => "AXGroup",
    }
}

pub(super) fn register(view: Id) {
    unsafe {
        class_addMethod(
            view,
            sel("accessibilityChildren"),
            children as *const c_void,
            c"@@:".as_ptr(),
        );
    }
}

extern "C" fn children(view: Id, _: Sel) -> Id {
    let tree = live(view).and_then(|live| {
        let s = live.try_borrow().ok()?;
        Some(AccessibilityTree::from_layout(
            s.window.layout.as_ref()?,
            s.window.focused,
        ))
    });
    unsafe {
        let array = msg_id(cls("NSMutableArray"), sel("array"));
        if let Some(tree) = tree {
            append(view, view, array, &tree.root);
        }
        array
    }
}

fn append(view: Id, parent: Id, array: Id, node: &AccessibilityNode) {
    unsafe {
        let make: unsafe extern "C" fn(Id, Sel, Id, NSRect, Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let element = make(
            cls("NSAccessibilityElement"),
            sel("accessibilityElementWithRole:frame:label:parent:"),
            nsstring(native_role(node.role)),
            screen_rect(view, node.bounds),
            nsstring(&node.label.replace('\0', "")),
            parent,
        );
        if element.is_null() {
            return;
        }
        msg_void_id(array, sel("addObject:"), element);
        if !node.children.is_empty() {
            let children = msg_id(cls("NSMutableArray"), sel("array"));
            for child in &node.children {
                append(view, element, children, child);
            }
            msg_void_id(element, sel("setAccessibilityChildren:"), children);
        }
    }
}
