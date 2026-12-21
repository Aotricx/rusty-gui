//! Exercise the exact same simulation, controls and card shipped by the example and gallery.
#[path = "../examples/agent_runs.rs"]
mod agent_runs;

use agent_runs::AgentRunsShowcase;
use rusty_gui::{platform::headless::HeadlessHost, *};

type Host = HeadlessHost<AgentRunsShowcase>;

fn mount(theme: Theme, compact: bool, width: u32) -> Host {
    Host::new(AgentRunsShowcase::new(), theme, width, 1200, 2., compact).with_padding(Insets::ZERO)
}

fn find<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a LayoutNode> {
    if node.label == name {
        Some(node)
    } else {
        node.children.iter().find_map(|child| find(child, name))
    }
}

fn control(host: &mut Host, name: &str) -> LayoutNode {
    find(&host.layout(), name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .clone()
}

fn press(host: &mut Host, name: &str) {
    let pos = control(host, name).bounds.center();
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    assert!(
        host.dispatch(&Event::PointerDown {
            pos,
            button,
            modifiers
        })
        .handled
    );
    assert!(
        host.dispatch(&Event::PointerUp {
            pos,
            button,
            modifiers
        })
        .handled
    );
}

fn key(host: &mut Host, key: Key) -> EventResponse {
    host.dispatch(&Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    })
}

fn playing(host: &mut Host) -> bool {
    control(host, "Play")
        .semantics
        .and_then(|s| s.states.checked)
        == Some(Toggled::True)
}

#[test]
fn responsive_modes_clear_probes_and_keep_the_active_tab_across_resizes() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let mut host = mount(theme.clone(), compact, 320);
            for variant in AgentRunsVariant::ALL {
                press(&mut host, variant.label());
                for width in [248, 288, 320, 390, 640, 1120] {
                    host.width = width;
                    let node = control(&mut host, variant.label());
                    assert_eq!(node.semantics.and_then(|s| s.states.selected), Some(true));
                    let size = host.widget.measure(
                        Constraints::loose(Size::new(width as f32, f32::INFINITY)),
                        &host.context(),
                    );
                    host.height = size.height.ceil() as u32;
                    let findings = host.audit();
                    assert!(findings.is_empty(), "{variant:?} {width} {findings:?}");
                    for name in ["Play", "Step", "Replay"] {
                        let r = control(&mut host, name).bounds;
                        assert!(r.height >= host.context().control_height());
                    }
                }
            }
        }
    }
}

#[test]
fn play_can_pause_step_finish_restart_and_retry() {
    let mut host = mount(Theme::default_light(), false, 800);
    assert!(!playing(&mut host));
    press(&mut host, AgentRunsVariant::Controls.label());
    assert!(playing(&mut host));
    assert!(host.is_tick_armed());
    let start = host.widget.card.runs().to_vec();
    host.step_tick(1_000.);
    let progress = host.widget.card.runs().to_vec();
    assert_ne!(progress, start);
    press(&mut host, "Play");
    assert!(!playing(&mut host));
    host.dispatch(&Event::Tick { dt_ms: 1_000. });
    assert_eq!(host.widget.card.runs(), progress);
    press(&mut host, "Step");
    assert_ne!(host.widget.card.runs(), progress);
    assert!(!playing(&mut host));
    press(&mut host, "Replay");
    assert_eq!(host.widget.card.runs(), start);
    assert_eq!(host.widget.card.variant(), AgentRunsVariant::Controls);
    host.step_tick(60_000.);
    assert!(!host.is_tick_armed());
    assert!(!playing(&mut host));
    press(&mut host, "Retry Tests");
    assert!(playing(&mut host));
    host.step_tick(60_000.);
    assert!(
        host.widget
            .card
            .runs()
            .iter()
            .all(|run| run.status == AgentRunStatus::Completed)
    );
    assert!(!host.is_tick_armed());
}

#[test]
fn reduced_motion_and_assistive_press_leave_the_clock_under_user_control() {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    let mut host = mount(theme, true, 320);
    let id = control(&mut host, AgentRunsVariant::Controls.label()).id;
    assert!(
        host.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
    assert_eq!(host.widget.card.variant(), AgentRunsVariant::Controls);
    assert!(!host.is_tick_armed());
    let initial = host.widget.card.runs().to_vec();
    let id = control(&mut host, "Step").id;
    assert!(
        host.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
    assert_ne!(host.widget.card.runs(), initial);
    assert!(!host.is_tick_armed());
    press(&mut host, "Replay");
    assert_eq!(host.widget.card.runs(), initial);
    assert!(!host.is_tick_armed());
    press(&mut host, "Stop Research");
    assert_eq!(host.widget.card.runs()[0].status, AgentRunStatus::Stopped);
    assert!(!host.is_tick_armed());
}

#[test]
fn keyboard_reaches_play_step_replay_tabs_and_can_leave_the_showcase() {
    let mut host = mount(Theme::default_dark(), true, 320);
    host.layout();
    host.focused = Some(host.widget.id());
    host.dispatch(&Event::FocusGained);
    assert!(key(&mut host, Key::Enter).handled);
    assert!(playing(&mut host));
    assert!(key(&mut host, Key::Tab).handled);
    assert!(key(&mut host, Key::Enter).handled);
    assert!(!playing(&mut host));
    assert!(key(&mut host, Key::Tab).handled);
    assert!(key(&mut host, Key::Enter).handled);
    assert!(playing(&mut host));
    assert!(key(&mut host, Key::Tab).handled);
    assert!(key(&mut host, Key::ArrowRight).handled);
    assert_eq!(host.widget.card.variant(), AgentRunsVariant::Expand);
    host.layout();
    assert!(key(&mut host, Key::Tab).handled);
    assert!(key(&mut host, Key::ArrowDown).handled);
    assert!(key(&mut host, Key::Enter).handled);
    assert!(host.widget.card.is_expanded("research"));
    assert!((0..20).any(|_| !key(&mut host, Key::Tab).handled));
}

#[test]
fn reduced_motion_change_halts_running_clock_before_next_step() {
    let mut host = mount(Theme::default_light(), false, 800);
    press(&mut host, "Play");
    let initial = host.widget.card.runs().to_vec();
    host.theme.motion.reduced = true;
    host.step_tick(1_000.);
    assert_eq!(host.widget.card.runs(), initial);
    assert!(!host.is_tick_armed());
    assert!(!playing(&mut host));
    press(&mut host, "Step");
    assert_ne!(host.widget.card.runs(), initial);
}

#[test]
fn merge_preserves_successes_alongside_failure_guidance() {
    let mut host = mount(Theme::default_dark(), true, 320);
    press(&mut host, "Merge");
    host.step_tick(60_000.);
    let tree = host.layout();
    let output = tree
        .children
        .iter()
        .flat_map(|n| &n.children)
        .find(|n| n.label.contains("Retry Tests"))
        .unwrap_or_else(|| panic!("missing merge guidance"));
    for run in host
        .widget
        .card
        .runs()
        .iter()
        .filter(|r| r.status == AgentRunStatus::Completed)
    {
        assert!(output.label.contains(&run.result), "{:?}", output.label);
    }
    assert!(host.audit().is_empty());
}

#[test]
fn standalone_merge_previews_results_and_replays_from_the_keyboard() {
    let view = AgentRunsShowcase::standalone(AgentRunsVariant::Merge);
    let mut host = HeadlessHost::new(
        Scrollable::new(view),
        Theme::default_dark(),
        320,
        580,
        2.,
        true,
    );
    assert!(host.audit().is_empty());
    assert!(!host.is_tick_armed());
    assert!(
        host.widget
            .child
            .card
            .runs()
            .iter()
            .all(|r| r.status.is_terminal())
    );
    for key in [Key::Tab, Key::Enter] {
        assert!(
            host.dispatch(&Event::KeyDown {
                keypad: false,
                key,
                modifiers: Modifiers::default()
            })
            .handled
        );
    }
    assert!(host.is_tick_armed());
    assert_eq!(
        host.widget.child.card.runs(),
        AgentRunsDemo::default().runs()
    );
    assert!(host.audit().is_empty());
}
