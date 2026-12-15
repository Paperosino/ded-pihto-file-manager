//! Exercise the same receipt-based context the Qt model owns.
use hics_fm_core::SelectionContext;

#[test]
fn shift_without_anchor_replaces_then_uses_display_order() {
    let order = [("z".to_owned(), 3), ("a".into(), 1), ("b".into(), 2)];
    let mut selection = SelectionContext::default();
    selection.select(&order[1], 1, &order);
    selection.select(&order[0], 2, &order);
    assert_eq!(selection.len(), 1, "Shift with no anchor must replace the Ctrl-only selection");
    assert!(selection.contains("z", &3), "clicked z must become anchor");
    selection.select(&order[1], 2, &order);
    assert_eq!(selection.len(), 2, "visible range z through a excludes b");
    assert!(!selection.contains("b", &2), "storage order leaked into the range");
}

#[test]
fn inverse_and_new_folder_do_not_adopt_invisible_items() {
    let rows = [("z".to_owned(), 3), ("a".into(), 1), ("b".into(), 2)];
    let mut selection = SelectionContext::default();
    selection.navigate("file:///original".into());
    selection.select(&rows[0], 0, &rows);
    selection.invert(&rows[..2]);
    assert_eq!(selection.len(), 1, "invert must not add hidden b");
    assert!(selection.contains("a", &1), "only a is visible and was unselected");
    for i in 0..16 {
        selection.navigate(format!("file:///other-{i}"));
        assert!(selection.is_empty(), "new folder {i} inherited a stale selection");
    }
    selection.navigate("file:///original".into());
    assert!(
        selection.contains("a", &1),
        "the sixteenth previous folder must retain the selected receipt"
    );
    assert!(!selection.contains("a", &7), "same name is not the selected object");
}
