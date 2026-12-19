//! Built-in automated UI geometry, alignment, hit-target, clipping, and WCAG contrast probes.
//!
//! Every widget test suite must run `audit_tree` across dark & light modes and desktop & compact
//! viewports, asserting zero findings before a widget can be considered done.

use crate::geometry::Rect;
use crate::layout::{ClipPolicy, LayoutNode, OverlapPolicy, WidgetRole};

/// Kind of UI invariant violation detected by `audit_tree`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindingKind {
    /// Node extends outside the viewport or its parent's bounds.
    OutOfBounds,
    /// Interactive control has zero width or height.
    CollapsedControl,
    /// Interactive control is smaller than the minimum hit target (`24px` desktop, `44px` compact).
    SmallHitTarget,
    /// Inner content overflows its node's padded content box.
    ContentOverflow,
    /// Two non-overlay sibling nodes overlap each other.
    SiblingOverlap,
    /// Foreground/background pair fails WCAG 2.2 AA contrast (`4.5:1` text, `3.0:1` UI).
    LowContrast,
    /// Interactive control has no accessible name (empty label and no semantics name).
    MissingAccessibleName,
    /// Focusable node resolves to a structural role (container, plain text) instead of a control role.
    FocusableContainer,
    /// Slider-like node has no numeric value range (`min < max`).
    SliderWithoutRange,
    /// Accessible name is a widget type or layout role name (`"Slider"`, `"Panel"`, `"Tabs"`)
    /// instead of the control's purpose.
    GenericAccessibleName,
    /// Accessible name is only the placeholder or an input format hint (`"YYYY-MM-DD"`).
    PlaceholderOnlyName,
}

/// A single actionable violation returned by `audit_tree`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeFinding {
    /// Violation category.
    pub kind: FindingKind,
    /// Label of the offending node.
    pub node: String,
    /// Human-readable diagnostic message.
    pub detail: String,
}

/// Minimum desktop interactive hit target in logical pixels.
pub const MIN_DESKTOP_TARGET: f32 = 24.0;
/// Minimum compact / touch interactive hit target in logical pixels.
pub const MIN_COMPACT_TARGET: f32 = 44.0;

/// Audits a laid-out widget tree against `viewport` and returns all violations.
///
/// Pass means the returned `Vec<ProbeFinding>` is empty.
#[must_use]
pub fn audit_tree(root: &LayoutNode, viewport: Rect, compact: bool) -> Vec<ProbeFinding> {
    let mut findings = Vec::new();
    audit_node(root, viewport, None, false, compact, &mut findings);
    findings
}

fn audit_node(
    node: &LayoutNode,
    viewport: Rect,
    parent_bounds: Option<Rect>,
    in_scroll_viewport: bool,
    compact: bool,
    findings: &mut Vec<ProbeFinding>,
) {
    const EPS: f32 = 0.5;

    // 1. Viewport containment check (skipped for scrolled descendants clipped intentionally).
    if !in_scroll_viewport
        && (node.bounds.x < viewport.x - EPS
            || node.bounds.y < viewport.y - EPS
            || node.bounds.right() > viewport.right() + EPS
            || node.bounds.bottom() > viewport.bottom() + EPS)
    {
        findings.push(ProbeFinding {
            kind: FindingKind::OutOfBounds,
            node: node.label.clone(),
            detail: format!("bounds {:?} exceed viewport {:?}", node.bounds, viewport),
        });
    }

    // 2. Parent containment check (for non-overlay, non-scrolled children).
    if node.role != WidgetRole::Overlay && !in_scroll_viewport {
        if let Some(parent) = parent_bounds {
            if node.bounds.x < parent.x - EPS
                || node.bounds.y < parent.y - EPS
                || node.bounds.right() > parent.right() + EPS
                || node.bounds.bottom() > parent.bottom() + EPS
            {
                findings.push(ProbeFinding {
                    kind: FindingKind::OutOfBounds,
                    node: node.label.clone(),
                    detail: format!("bounds {:?} exceed parent bounds {:?}", node.bounds, parent),
                });
            }
        }
    }

    // 3. Interactive hit-target checks.
    if node.interactive {
        if node.bounds.is_empty() {
            findings.push(ProbeFinding {
                kind: FindingKind::CollapsedControl,
                node: node.label.clone(),
                detail: format!("interactive control has empty bounds {:?}", node.bounds),
            });
        } else {
            let min_target = if compact {
                MIN_COMPACT_TARGET
            } else {
                MIN_DESKTOP_TARGET
            };
            if node.bounds.width + EPS < min_target || node.bounds.height + EPS < min_target {
                findings.push(ProbeFinding {
                    kind: FindingKind::SmallHitTarget,
                    node: node.label.clone(),
                    detail: format!(
                        "size {:.1}x{:.1} is below minimum {:.1}px target ({})",
                        node.bounds.width,
                        node.bounds.height,
                        min_target,
                        if compact { "compact" } else { "desktop" }
                    ),
                });
            }
        }
    }

    // 3b. Accessibility semantics lint.
    audit_semantics(node, findings);

    // 4. Content overflow / squeezed padding check.
    if let Some(content) = node.content_bounds {
        let inner = node.bounds.inset(node.padding);
        if content.x < inner.x - EPS
            || content.y < inner.y - EPS
            || content.right() > inner.right() + EPS
            || content.bottom() > inner.bottom() + EPS
        {
            findings.push(ProbeFinding {
                kind: FindingKind::ContentOverflow,
                node: node.label.clone(),
                detail: format!(
                    "content {:?} spills outside padded inner rect {:?}",
                    content, inner
                ),
            });
        }
    }

    // 5. Contrast check.
    if let Some(sample) = node.contrast {
        let required = if sample.large_or_ui { 3.0 } else { 4.5 };
        let actual = sample.fg.contrast_ratio(sample.bg);
        if actual + 0.01 < required {
            findings.push(ProbeFinding {
                kind: FindingKind::LowContrast,
                node: node.label.clone(),
                detail: format!(
                    "contrast {:.2}:1 ({} on {}) is below {:.1}:1",
                    actual,
                    sample.fg.to_hex(),
                    sample.bg.to_hex(),
                    required
                ),
            });
        }
    }

    // 6. Sibling overlap check (ignoring overlays and intentional stack containers).
    if node.overlap_policy == OverlapPolicy::Forbid {
        for i in 0..node.children.len() {
            let a = &node.children[i];
            if a.role == WidgetRole::Overlay || a.bounds.is_empty() {
                continue;
            }
            for b in &node.children[(i + 1)..] {
                if b.role == WidgetRole::Overlay || b.bounds.is_empty() {
                    continue;
                }
                if a.bounds.overlaps(&b.bounds, 1.0) {
                    findings.push(ProbeFinding {
                        kind: FindingKind::SiblingOverlap,
                        node: format!("{} <-> {}", a.label, b.label),
                        detail: format!("siblings overlap: {:?} and {:?}", a.bounds, b.bounds),
                    });
                }
            }
        }
    }

    let child_in_scroll = in_scroll_viewport || node.clip_policy == ClipPolicy::ScrollViewport;
    for child in &node.children {
        audit_node(
            child,
            viewport,
            Some(node.bounds),
            child_in_scroll,
            compact,
            findings,
        );
    }
}

fn audit_semantics(node: &LayoutNode, findings: &mut Vec<ProbeFinding>) {
    use crate::accessibility::{AccessRole, AccessValue};
    let sem = node.semantics.as_ref();
    let role = sem
        .and_then(|s| s.role)
        .unwrap_or_else(|| AccessRole::from_widget_role(node.role));
    let name = sem
        .and_then(|s| s.name.as_deref())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(node.label.as_str());
    let hidden = sem.is_some_and(|s| s.states.hidden);
    if node.interactive && !hidden && name.trim().is_empty() {
        findings.push(ProbeFinding {
            kind: FindingKind::MissingAccessibleName,
            node: node.label.clone(),
            detail: format!(
                "interactive {role:?} at {:?} has no accessible name",
                node.bounds
            ),
        });
    }
    if !hidden && !crate::accessibility::is_layout_only(node) {
        let placeholder = sem.and_then(|s| s.placeholder.as_deref());
        match crate::accessibility::name_issue(name, placeholder, role) {
            Some(crate::accessibility::NameIssue::Generic) => findings.push(ProbeFinding {
                kind: FindingKind::GenericAccessibleName,
                node: node.label.clone(),
                detail: format!(
                    "{role:?} is named {name:?}, a widget type name; use its visible label or heading"
                ),
            }),
            Some(crate::accessibility::NameIssue::PlaceholderOnly) => findings.push(ProbeFinding {
                kind: FindingKind::PlaceholderOnlyName,
                node: node.label.clone(),
                detail: format!(
                    "{role:?} is named {name:?}, only its placeholder or format hint; add a label"
                ),
            }),
            None => {}
        }
    }
    if node.interactive && !hidden && role.is_structural() {
        findings.push(ProbeFinding {
            kind: FindingKind::FocusableContainer,
            node: node.label.clone(),
            detail: format!("focusable node has structural role {role:?}; declare a control role"),
        });
    }
    if role.is_range() {
        let ok = matches!(
            sem.and_then(|s| s.value.as_ref()),
            Some(AccessValue::Number { now, min, max, .. })
                if min.is_finite() && max.is_finite() && now.is_finite() && min < max
        );
        if !ok {
            findings.push(ProbeFinding {
                kind: FindingKind::SliderWithoutRange,
                node: node.label.clone(),
                detail: "slider must expose a finite numeric value with min < max".to_string(),
            });
        }
    }
}
