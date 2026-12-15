use super::*;
use kea_core::{Kind, Recording, Size};
use kea_session::Session;

fn point(column: usize) -> TerminalPoint {
    TerminalPoint { row: 0, column }
}

#[test]
fn edge_autoscroll_is_local_directional_and_bounded() {
    for owner in [
        MouseOwner::LocalSimple,
        MouseOwner::LocalBlock,
        MouseOwner::LocalAdd,
    ] {
        assert_eq!(edge_scroll_lines(owner, 0., 100., 10.), 1);
        assert_eq!(edge_scroll_lines(owner, 9., 100., 10.), 1);
        assert_eq!(edge_scroll_lines(owner, 10., 100., 10.), 0);
        assert_eq!(edge_scroll_lines(owner, 89., 100., 10.), 0);
        assert_eq!(edge_scroll_lines(owner, 90., 100., 10.), -1);
        assert_eq!(edge_scroll_lines(owner, -20., 100., 10.), 3);
        assert_eq!(edge_scroll_lines(owner, 120., 100., 10.), -3);
        assert_eq!(edge_scroll_lines(owner, -1000., 100., 10.), 8);
        assert_eq!(edge_scroll_lines(owner, 1000., 100., 10.), -8);
    }
    for y in [-1000., 0., 50., 100., 1000.] {
        assert_eq!(edge_scroll_lines(MouseOwner::Forward, y, 100., 10.), 0);
    }
    for (y, height, line_height) in [
        (0., 10., 10.),
        (0., 100., 0.),
        (f32::NAN, 100., 10.),
        (0., f32::INFINITY, 10.),
        (0., 100., f32::NAN),
    ] {
        assert_eq!(
            edge_scroll_lines(MouseOwner::LocalSimple, y, height, line_height),
            0
        );
    }
}

#[test]
fn local_shift_drag_freezes_without_overriding_forwarded_shift() {
    for owner in [MouseOwner::LocalSimple, MouseOwner::LocalBlock] {
        assert!(owner.freezes(true));
        assert!(!owner.freezes(false));
    }
    assert!(!MouseOwner::Forward.freezes(true));
    assert!(MouseOwner::LocalAdd.freezes(false));
}

#[test]
fn ownership_and_drag_phase_are_latched_at_press() {
    assert_eq!(
        mouse_owner(false, false, false, true, true, false),
        MouseOwner::LocalBlock
    );
    let mut gesture = Gesture::new(point(1), MouseOwner::LocalBlock, true, false, true);
    assert!(!gesture.shift_extend, "a rectangle starts at its own press");
    assert!(gesture.moved_to(point(2)));
    assert_eq!(gesture.owner, MouseOwner::LocalBlock);
    assert!(
        gesture.moved_to(point(1)),
        "returning to the anchor must update the range"
    );
}

#[test]
fn reporting_override_and_explicit_entry_have_independent_ownership() {
    for alt in [false, true] {
        let local = if alt {
            MouseOwner::LocalBlock
        } else {
            MouseOwner::LocalSimple
        };
        assert_eq!(
            mouse_owner(true, true, false, false, alt, false),
            MouseOwner::Forward
        );
        assert_eq!(mouse_owner(true, true, false, true, alt, false), local);
        assert_eq!(mouse_owner(true, false, false, true, alt, true), local);
        assert_eq!(
            mouse_owner(true, false, false, true, alt, false),
            MouseOwner::Forward
        );
        let plain = if alt {
            MouseOwner::LocalAdd
        } else {
            MouseOwner::LocalSimple
        };
        assert_eq!(mouse_owner(true, false, true, false, alt, false), plain);
        assert_eq!(mouse_owner(false, false, false, false, alt, false), plain);
        assert_eq!(
            mouse_owner(true, true, false, false, alt, true),
            MouseOwner::Forward
        );
        assert_eq!(
            mouse_owner(false, true, false, false, alt, true),
            MouseOwner::LocalAdd
        );
    }
}

#[test]
fn local_pointer_policy_suppresses_reserved_hover() {
    assert!(hover_is_local(true, true, false, true));
    assert!(!hover_is_local(true, true, false, false));
    assert!(!hover_is_local(true, false, false, true));
    assert!(hover_is_local(true, false, true, false));
}

#[test]
fn explicit_and_shift_clicks_preserve_their_anchor() {
    let explicit = Gesture::new(point(1), MouseOwner::LocalSimple, false, false, true);
    assert!(!explicit.shift_extend);
    let extended = Gesture::new(point(1), MouseOwner::LocalSimple, true, false, true);
    assert!(extended.shift_extend);
    let fresh = Gesture::new(point(1), MouseOwner::LocalSimple, true, false, false);
    assert!(!fresh.shift_extend);
}

#[test]
fn ordinary_shift_extension_survives_freeze_but_ctrl_shift_starts_over() {
    let start = |control| Gesture::new(point(1), MouseOwner::LocalSimple, true, control, true);
    assert!(start(false).shift_extend);
    assert!(!start(true).shift_extend);
}

#[test]
fn shift_click_keeps_existing_range_through_mouse_down_and_up() {
    let size = Size::new(12, 2).unwrap();
    let mut recording = Recording::new(size).unwrap();
    recording
        .append(0, Kind::Output(b"initial".to_vec()))
        .unwrap();
    let mut session = Session::from_recording(recording).unwrap();
    session.begin_terminal_selection(TerminalPoint { row: 0, column: 0 });
    session.update_terminal_selection(TerminalPoint { row: 0, column: 2 });

    let gesture = Gesture::new(
        point(5),
        MouseOwner::LocalSimple,
        true,
        false,
        session.terminal_has_selection(),
    );
    assert!(gesture.shift_extend);
    session.freeze_display();
    session.extend_terminal_selection(point(5));
    assert_eq!(session.terminal_selection_text().as_deref(), Some("initia"));
    assert!(!session.is_history());
    session.freeze_display();
    session.extend_terminal_selection(point(1));
    assert_eq!(session.terminal_selection_text().as_deref(), Some("in"));
    assert!(session.add_terminal_selection(point(6)));
    session.extend_terminal_selection(point(4));
    assert_eq!(
        session.terminal_selection_text().as_deref(),
        Some("in\nial")
    );
    session.clear_terminal_selection();
    session.go_live();
    assert!(!session.terminal_local_selection_active());
}

#[test]
fn shift_drag_keeps_explicit_caret_anchor_without_child_or_history_effects() {
    let size = Size::new(12, 2).unwrap();
    let mut recording = Recording::new(size).unwrap();
    recording
        .append(0, Kind::Output(b"initial".to_vec()))
        .unwrap();
    let mut session = Session::from_recording(recording).unwrap();
    session.place_terminal_selection_caret(point(0));
    let gesture = Gesture::new(
        point(4),
        MouseOwner::LocalSimple,
        true,
        false,
        session.terminal_local_selection_active(),
    );
    assert!(gesture.shift_extend);
    session.freeze_display();
    session.extend_terminal_selection(point(4));
    assert_eq!(session.terminal_selection_text().as_deref(), Some("initi"));
    assert!(!session.is_history());
}

#[test]
fn copy_requires_the_exact_platform_chord() {
    assert_eq!(
        local_key_for_platform(
            "c",
            KeyModifiers {
                control: true,
                ..Default::default()
            },
            false,
            true,
        ),
        LocalKey::Copy
    );
    assert_eq!(
        local_key_for_platform(
            "c",
            KeyModifiers {
                platform: true,
                ..Default::default()
            },
            true,
            true,
        ),
        LocalKey::Copy
    );
    assert_eq!(
        local_key_for_platform(
            "c",
            KeyModifiers {
                platform: true,
                shift: true,
                ..Default::default()
            },
            true,
            true,
        ),
        LocalKey::Forward
    );
    assert_eq!(
        local_key_for_platform(
            "c",
            KeyModifiers {
                platform: true,
                control: true,
                ..Default::default()
            },
            true,
            true,
        ),
        LocalKey::Forward
    );
    assert_eq!(
        local_key_for_platform(
            "c",
            KeyModifiers {
                platform: true,
                function: true,
                ..Default::default()
            },
            true,
            true,
        ),
        LocalKey::Forward
    );
    assert_eq!(
        local_key_for_platform(
            "c",
            KeyModifiers {
                platform: true,
                ..Default::default()
            },
            false,
            false,
        ),
        LocalKey::Forward
    );
}

#[test]
fn local_keyboard_policy_is_selection_only_and_fail_open() {
    assert_eq!(
        local_key("escape", false, false, false, false, false, true),
        LocalKey::Escape
    );
    assert_eq!(
        local_key("right", true, false, false, false, false, true),
        LocalKey::Move {
            motion: SelectionMotion::Right,
            extend: true
        }
    );
    assert_eq!(
        local_key("enter", false, false, false, false, false, true),
        LocalKey::Forward
    );
    assert_eq!(
        local_key("x", false, true, false, false, false, true),
        LocalKey::Forward
    );
}

#[test]
fn forwarded_motion_can_change_modifiers_after_press() {
    let mut gesture = Gesture::new(point(1), MouseOwner::Forward, false, false, false);
    assert!(!gesture.moved_to(point(1)));
    assert_eq!(gesture.owner, MouseOwner::Forward);
    let point = point(2);
    let plain = crate::terminal::mouse::encode_pointer(
        kea_alacritty::MouseEncoding::Sgr,
        crate::terminal::mouse::PointerEvent::Motion,
        Some(crate::terminal::mouse::PointerButton::Left),
        point,
        false,
        false,
        false,
    )
    .unwrap();
    let shifted = crate::terminal::mouse::encode_pointer(
        kea_alacritty::MouseEncoding::Sgr,
        crate::terminal::mouse::PointerEvent::Motion,
        Some(crate::terminal::mouse::PointerButton::Left),
        point,
        true,
        false,
        false,
    )
    .unwrap();
    assert_ne!(plain, shifted);
}
