//! Keep input and assistive identities with controls when the host replaces a snapshot.
use super::agent::chat_kit::Targets;
use crate::{AccessAction, prelude::*};
use std::{collections::HashMap, hash::Hash};

pub(super) struct Controls<K> {
    pub id: WidgetId,
    pub targets: Targets,
    pub keys: Vec<K>,
}
impl<K: Eq + Hash> Controls<K> {
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            targets: Targets::default(),
            keys: vec![],
        }
    }

    pub fn replace(&mut self, keys: Vec<K>) {
        let old: HashMap<_, _> = self
            .keys
            .iter()
            .enumerate()
            .map(|(i, key)| (key, i))
            .collect();
        let before: Vec<_> = keys.iter().map(|k| old.get(k).copied()).collect();
        let active = self.targets.active;
        self.targets.reorder(&before);
        // A removed control leaves the keyboard on its successor, or the last remaining one.
        if self.targets.active.is_none() && !keys.is_empty() {
            self.targets.active = active.map(|i| i.min(keys.len() - 1));
        }
        self.keys = keys;
    }
    pub fn place(&mut self, rects: Vec<Rect>) {
        self.targets.set(rects, vec![true; self.keys.len()]);
    }
    pub fn event(&mut self, e: &Event, c: &UiContext<'_>) -> (EventResponse, Option<usize>) {
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if c.focused.is_none() && !self.keys.is_empty() {
                self.targets.focus_edge(!modifiers.shift);
                return (
                    EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    },
                    None,
                );
            }
        }
        if matches!(
            e,
            Event::KeyDown {
                key: Key::Escape,
                ..
            } | Event::LongPress { .. }
                | Event::Scroll { .. }
        ) {
            self.targets.pressed = None;
        }
        self.targets.handle(e, self.id, c, true)
    }
    pub fn access(&mut self, id: WidgetId, a: &AccessAction) -> (EventResponse, Option<usize>) {
        if matches!(a, AccessAction::Press | AccessAction::Focus) {
            if let Some(i) = self.targets.index_of(id) {
                if !self.targets.rects[i].is_empty() {
                    self.targets.active = Some(i);
                    self.targets.pressed = None;
                    return (
                        EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        },
                        (*a == AccessAction::Press).then_some(i),
                    );
                }
            }
        }
        (EventResponse::IGNORED, None)
    }
}

use std::{cell::RefCell, rc::Rc};

/// Only visible controls have tooltips. Moving an item offscreen drops its layer.
#[derive(Default)]
pub(super) struct Hints {
    tips: HashMap<WidgetId, Tooltip>,
    // Arrow keys can take over from a click before Tab makes outer rings visible.
    keyboard: Option<bool>,
    pub layers: Option<Rc<RefCell<LayerStack>>>,
}
impl Hints {
    pub fn navigating(&self) -> bool {
        self.keyboard == Some(true)
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focus_visible: self.keyboard.unwrap_or(ctx.focus_visible),
            ..*ctx
        }
    }
    pub fn clear(&mut self) {
        self.tips.clear()
    }
    pub fn layout<'a>(
        &mut self,
        node: &mut LayoutNode,
        items: impl Iterator<Item = (WidgetId, Rect, &'a str)>,
        ctx: &UiContext<'_>,
    ) {
        let ctx = &self.context(ctx);
        let mut old = std::mem::take(&mut self.tips);
        for (id, r, label) in items {
            if label.is_empty() {
                continue;
            }
            let mut tip = old.remove(&id).unwrap_or_else(|| {
                let tip = Tooltip::new(label).with_target(id);
                match &self.layers {
                    Some(stack) => tip.with_layers(stack.clone()),
                    None => tip,
                }
            });
            let popup = tip.layout(r, ctx);
            if tip.is_visible() {
                node.children.push(popup);
            }
            self.tips.insert(id, tip);
        }
    }
    pub fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for tip in self.tips.values() {
            tip.paint(canvas, ctx)
        }
    }
    pub fn event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match e {
            Event::KeyDown { .. } if ctx.focused.is_some() => {
                if !self.navigating() {
                    // Discard the old pointer hint before showing the active key's name.
                    self.clear();
                }
                self.keyboard = Some(true);
            }
            Event::PointerMove(_) | Event::PointerDown { .. } => self.keyboard = Some(false),
            Event::FocusLost => self.keyboard = None,
            _ => {}
        }
        let ctx = &self.context(ctx);
        self.tips.values_mut().fold(EventResponse::IGNORED, |r, t| {
            r.merge(t.handle_event(e, ctx))
        })
    }
    pub fn wants_tick(&self) -> bool {
        self.tips.values().any(Widget::wants_tick)
    }
}
