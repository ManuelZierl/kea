use super::*;

#[test]
fn switching_retains_the_entire_owned_context() {
    let mut tabs = Tabs::default();
    let a = tabs.insert(("draft A".to_string(), vec![1, 2])).unwrap();
    let b = tabs.insert(("draft B".to_string(), vec![3])).unwrap();
    tabs.get_mut(a).unwrap().1.push(4); // background output
    assert!(tabs.activate(a));
    assert_eq!(tabs.active().unwrap(), &("draft A".into(), vec![1, 2, 4]));
    assert_eq!(tabs.get(b).unwrap().0, "draft B");
    assert!(!tabs.activate(TabId(999)));
    assert_eq!(tabs.active_id(), Some(a));
}

#[test]
fn close_and_reorder_use_ids_not_positions() {
    let mut tabs = Tabs::default();
    let a = tabs.insert("A").unwrap();
    let b = tabs.insert("B").unwrap();
    let c = tabs.insert("C").unwrap();
    assert!(tabs.reorder(a, c));
    assert_eq!(tabs.active_id(), Some(c));
    assert_eq!(tabs.remove(b), Some("B"));
    assert_eq!(tabs.active_id(), Some(c));
    assert_eq!(tabs.remove(c), Some("C"));
    assert_eq!(tabs.active_id(), Some(a));
    assert_eq!(tabs.remove(c), None); // stale confirmation is harmless
    assert_eq!(tabs.remove(a), Some("A"));
    assert!(tabs.is_empty());
    assert_eq!(tabs.active_id(), None);
    assert_eq!(tabs.adjacent(true), None);
    let d = tabs.insert("D").unwrap();
    assert!(d.0 > c.0); // closed identities are never reused
}

#[test]
fn cycling_wraps_but_reordering_stops_at_edges() {
    let mut tabs = Tabs::default();
    let a = tabs.insert("A").unwrap();
    let b = tabs.insert("B").unwrap();
    let c = tabs.insert("C").unwrap();
    assert_eq!(tabs.adjacent(true), Some(a));
    assert_eq!(tabs.adjacent(false), Some(b));
    assert!(!tabs.move_active(true));
    assert!(tabs.move_active(false));
    assert_eq!(
        tabs.iter().map(|(id, _)| id).collect::<Vec<_>>(),
        vec![a, c, b]
    );
    assert_eq!(tabs.active_id(), Some(c));
}

#[test]
fn removing_active_selects_neighbor_without_dropping_other_contexts() {
    let mut tabs = Tabs::default();
    let a = tabs.insert("A").unwrap();
    let b = tabs.insert("B").unwrap();
    let c = tabs.insert("C").unwrap();
    tabs.activate(b);
    tabs.remove(b);
    assert_eq!(tabs.active_id(), Some(c));
    tabs.remove(c);
    assert_eq!(tabs.active_id(), Some(a));
}

#[test]
fn transfer_moves_the_same_allocation_and_preserves_identity() {
    let mut source = Tabs::default();
    let mut destination = Tabs::default();
    let session = Box::new(String::from("draft"));
    let address = std::ptr::from_ref(session.as_ref());
    let first = source.insert(session).unwrap();
    let other = destination.insert(Box::default()).unwrap();
    assert_ne!(first, other);
    assert!(!source.transfer_to(first, &mut destination, 2));
    assert_eq!(source.active_id(), Some(first));
    assert_eq!(destination.active_id(), Some(other));
    assert!(source.transfer_to(first, &mut destination, 0));
    assert!(source.is_empty());
    assert_eq!(source.active_id(), None);
    assert_eq!(destination.active_id(), Some(first));
    assert_eq!(destination.adjacent(true), Some(other));
    assert_eq!(
        std::ptr::from_ref(destination.active().unwrap().as_ref()),
        address
    );
    assert!(!source.transfer_to(first, &mut destination, 0));
    assert!(destination.transfer_to(first, &mut source, 0));
    assert_eq!(destination.active_id(), Some(other));
    assert_eq!(source.active_id(), Some(first));
}

#[test]
fn full_destination_keeps_the_source_session() {
    let mut source = Tabs::default();
    let mut destination = Tabs::default();
    let id = source.insert(42).unwrap();
    for n in 0..MAX_TERMINALS {
        destination.insert(n).unwrap();
    }
    assert!(!source.transfer_to(id, &mut destination, 0));
    assert_eq!(source.active(), Some(&42));
}

#[test]
fn capacity_failure_returns_ownership_and_does_not_change_selection() {
    let mut tabs = Tabs::default();
    for n in 0..MAX_TERMINALS {
        tabs.insert(n).unwrap();
    }
    let active = tabs.active_id();
    assert!(tabs.is_full());
    assert_eq!(tabs.insert(12345), Err(12345));
    assert_eq!(tabs.len(), MAX_TERMINALS);
    assert_eq!(tabs.active_id(), active);
    let first = tabs.iter().next().unwrap().0;
    tabs.remove(first).unwrap();
    assert!(tabs.insert(12345).is_ok());
}

#[test]
fn preview_crosses_original_midpoints_in_both_directions() {
    let widths = [120., 40., 200.];
    assert_eq!(drag_slot(&widths, 0, 139.), Some(0));
    assert_eq!(drag_slot(&widths, 0, 140.), Some(1));
    assert_eq!(drag_slot(&widths, 0, 260.), Some(2));
    assert_eq!(drag_slot(&widths, 2, 60.), Some(1));
    assert_eq!(drag_slot(&widths, 2, 59.), Some(0));
    assert_eq!(drag_slot(&widths, 3, 10.), None);
}

#[test]
fn external_preview_uses_destination_midpoints() {
    let widths = [120., 40., 200.];
    assert_eq!(drag_slot_external(&widths, 0.), Some(0));
    assert_eq!(drag_slot_external(&widths, 60.), Some(1));
    assert_eq!(drag_slot_external(&widths, 159.), Some(2));
    assert_eq!(drag_slot_external(&widths, 360.), Some(3));
}

#[test]
fn inserting_existing_tab_preserves_identity_and_destination_order() {
    let mut tabs = Tabs::default();
    let existing = tabs.insert("existing").unwrap();
    let moved = TabId(existing.0 + 1000);
    assert!(tabs.insert_existing(moved, "moved", 0).is_ok());
    assert_eq!(
        tabs.iter()
            .map(|(id, value)| (id, *value))
            .collect::<Vec<_>>(),
        vec![(moved, "moved"), (existing, "existing")]
    );
    assert_eq!(tabs.active_id(), Some(moved));
    assert!(tabs.insert_existing(moved, "duplicate", 0).is_err());
}
