//! NavigationHistory accessors and seek semantics for keyboard history navigation.
use hics_fm_core::{NavigationHistory, Uri, UriError};

fn locations(names: &[&str]) -> Result<Vec<Uri>, UriError> {
    names.iter().map(|name| Uri::from_absolute_bytes(format!("/{name}").as_bytes())).collect()
}

fn history(locations: &[Uri]) -> NavigationHistory {
    let mut history = NavigationHistory::default();
    for location in locations {
        history.visit(location.clone());
    }
    history
}

fn location(name: &str) -> Result<Uri, UriError> {
    Uri::from_absolute_bytes(format!("/{name}").as_bytes())
}

#[test]
fn visits_are_reported_in_visit_order_and_cursor_tracks_current() -> Result<(), UriError> {
    let expected = locations(&["a", "b", "c"])?;
    let mut history = history(&expected);

    assert_eq!(
        history.visits(),
        expected.as_slice(),
        "visits must report the retained branch in visit order: {history:?}"
    );
    assert_eq!(
        history.cursor(),
        expected.len() - 1,
        "the cursor must address the latest visit: {history:?}"
    );
    assert_eq!(
        history.current(),
        expected.last(),
        "the latest visit must be the current location: {history:?}"
    );

    history.visit(location("d")?);
    assert_eq!(
        history.cursor(),
        history.visits().len() - 1,
        "a new visit must advance the cursor to the appended tail: {history:?}"
    );
    assert_eq!(
        history.visits().last(),
        history.current(),
        "the cursor after a new visit must agree with visits(): {history:?}"
    );
    Ok(())
}

#[test]
fn seek_reaches_every_valid_index_in_both_directions() -> Result<(), UriError> {
    let expected = locations(&["a", "b", "c", "d"])?;
    let mut history = history(&expected);

    for index in 0..expected.len() {
        assert_eq!(
            history.seek(index),
            Some(expected[index].clone()),
            "seek({index}) must return the selected visit: {history:?}"
        );
        assert_eq!(
            history.cursor(),
            index,
            "seek({index}) must place the cursor at that retained visit: {history:?}"
        );
        assert_eq!(
            history.current(),
            Some(&expected[index]),
            "seek({index}) must move current() to the requested visit: {history:?}"
        );
        assert_eq!(
            history.visits(),
            expected.as_slice(),
            "seek({index}) must not add, remove, or reorder retained visits: {history:?}"
        );
    }

    for index in (0..expected.len()).rev() {
        assert_eq!(
            history.seek(index),
            Some(expected[index].clone()),
            "backward seek({index}) must return the selected visit: {history:?}"
        );
        assert_eq!(
            history.cursor(),
            index,
            "backward seek({index}) must place the cursor at that visit: {history:?}"
        );
        assert_eq!(
            history.current(),
            Some(&expected[index]),
            "backward seek({index}) must move current() to the requested visit: {history:?}"
        );
    }
    Ok(())
}

#[test]
fn empty_history_has_no_valid_seek_index() {
    let mut history = NavigationHistory::default();

    assert!(history.visits().is_empty(), "a fresh history must retain no visits: {history:?}");
    assert_eq!(
        history.seek(0),
        None,
        "seek(0) must be rejected when no visit has been recorded: {history:?}"
    );
    assert!(history.visits().is_empty(), "a rejected seek must not create a visit: {history:?}");
    assert_eq!(
        history.current(),
        None,
        "a rejected seek must leave the empty history without a current location: {history:?}"
    );
}

#[test]
fn invalid_high_seek_keeps_cursor_and_branch_unchanged() -> Result<(), UriError> {
    let expected = locations(&["a", "b", "c"])?;
    let mut history = history(&expected);
    assert_eq!(
        history.seek(1),
        Some(expected[1].clone()),
        "precondition: seek(1) must select b: {history:?}"
    );
    assert_eq!(
        history.cursor(),
        1,
        "precondition: the cursor must be at b before the invalid seeks: {history:?}"
    );

    let retained = history.visits().to_vec();
    for index in [retained.len(), retained.len() + 1, usize::MAX] {
        assert_eq!(
            history.seek(index),
            None,
            "an out-of-range seek({index}) must report that it was rejected: {history:?}"
        );
        assert_eq!(
            history.cursor(),
            1,
            "an out-of-range seek({index}) must leave the cursor unchanged: {history:?}"
        );
        assert_eq!(
            history.current(),
            Some(&expected[1]),
            "an out-of-range seek({index}) must keep b as the current location: {history:?}"
        );
        assert_eq!(
            history.visits(),
            retained.as_slice(),
            "an out-of-range seek({index}) must not change the retained branch: {history:?}"
        );
    }
    Ok(())
}

#[test]
fn seek_back_then_revisit_current_keeps_the_forward_branch() -> Result<(), UriError> {
    let expected = locations(&["a", "b", "c", "d"])?;
    let mut history = history(&expected);
    assert_eq!(
        history.seek(1),
        Some(expected[1].clone()),
        "precondition: seek(1) must select and return b: {history:?}"
    );
    assert_eq!(
        history.current(),
        Some(&expected[1]),
        "precondition: seek(1) must move to b: {history:?}"
    );

    history.visit(expected[1].clone());
    assert_eq!(
        history.visits(),
        expected.as_slice(),
        "revisiting the current URI after a seek must preserve the forward branch: {history:?}"
    );
    assert_eq!(
        history.cursor(),
        1,
        "revisiting the current URI must keep the cursor at b: {history:?}"
    );
    assert!(
        history.can_forward(),
        "revisiting the current URI after a seek must not discard forward destinations: {history:?}"
    );
    assert_eq!(
        history.forward(),
        Some(expected[2].clone()),
        "the preserved forward branch must still reach c: {history:?}"
    );

    assert_eq!(
        history.seek(1),
        Some(expected[1].clone()),
        "precondition: seek(1) must select b again before replacing the branch: {history:?}"
    );
    let replacement = location("e")?;
    history.visit(replacement.clone());
    let replacement_branch = [expected[0].clone(), expected[1].clone(), replacement.clone()];
    assert_eq!(
        history.visits(),
        replacement_branch.as_slice(),
        "a different URI after a seek must replace the forward branch: {history:?}"
    );
    assert_eq!(
        history.cursor(),
        2,
        "the replacement visit must become the tail of the history: {history:?}"
    );
    assert!(
        !history.can_forward(),
        "a different URI after a seek must discard the old forward branch: {history:?}"
    );
    Ok(())
}

#[test]
fn limit_keeps_the_newest_visits_and_rejects_seek_past_the_tail() -> Result<(), UriError> {
    let mut history = NavigationHistory::default();
    for n in 0..=NavigationHistory::LIMIT {
        let location = Uri::from_absolute_bytes(format!("/visit/{n}").as_bytes())?;
        history.visit(location);
    }
    let oldest = Uri::from_absolute_bytes(b"/visit/1")?;
    let newest =
        Uri::from_absolute_bytes(format!("/visit/{}", NavigationHistory::LIMIT).as_bytes())?;

    assert_eq!(
        history.visits().len(),
        NavigationHistory::LIMIT,
        "the limit must retain exactly LIMIT visits after LIMIT + 1 navigations: {history:?}"
    );
    assert_eq!(
        history.visits().first(),
        Some(&oldest),
        "the oldest visit must have been evicted, not the newest: {history:?}"
    );
    assert_eq!(
        history.visits().last(),
        Some(&newest),
        "the newest visit must remain at the tail: {history:?}"
    );
    assert_eq!(
        history.cursor(),
        NavigationHistory::LIMIT - 1,
        "the cursor must address the newest retained visit at the limit: {history:?}"
    );

    assert_eq!(
        history.seek(0),
        Some(oldest.clone()),
        "seek(0) must return the oldest retained visit at the limit: {history:?}"
    );
    assert_eq!(
        history.current(),
        Some(&oldest),
        "seek(0) must still reach the oldest retained visit at the limit: {history:?}"
    );
    assert_eq!(
        history.cursor(),
        0,
        "seek(0) must place the cursor at the oldest retained visit: {history:?}"
    );

    assert_eq!(
        history.seek(NavigationHistory::LIMIT - 1),
        Some(newest.clone()),
        "seek(LIMIT - 1) must return the newest retained visit: {history:?}"
    );
    assert_eq!(
        history.current(),
        Some(&newest),
        "seek(LIMIT - 1) must reach the newest retained visit: {history:?}"
    );

    assert_eq!(
        history.seek(NavigationHistory::LIMIT),
        None,
        "seek(LIMIT) must report that the index is out of range: {history:?}"
    );
    assert_eq!(
        history.cursor(),
        NavigationHistory::LIMIT - 1,
        "seek(LIMIT) is out of range and must leave the cursor unchanged: {history:?}"
    );
    assert_eq!(
        history.current(),
        Some(&newest),
        "seek(LIMIT) must keep the newest retained visit current: {history:?}"
    );
    Ok(())
}
