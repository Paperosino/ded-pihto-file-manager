//! Session preference for the width of the Places sidebar.
//!
//! Values are logical (unscaled) pixels. QML applies the same range through
//! `Theme.scaled`, so switching UI scale keeps the preference meaningful.

use super::{request_save, runtime_store};

const MIN: i32 = 160;
const MAX: i32 = 480;
const DEFAULT: i32 = 224;

pub(super) fn validate(value: Option<i32>) -> Option<i32> {
    value.filter(|n| (MIN..=MAX).contains(n))
}

pub(crate) fn places_width() -> i32 {
    runtime_store()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .session
        .places_width
        .unwrap_or(DEFAULT)
}

pub(crate) fn set_places_width(value: i32) {
    if !(MIN..=MAX).contains(&value) {
        return;
    }
    let mut state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let next = (value != DEFAULT).then_some(value);
    if state.session.places_width != next {
        state.session.places_width = next;
        request_save();
    }
}

#[cfg(test)]
mod tests {
    use crate::view_store::Session;

    #[test]
    fn places_width_round_trips_and_rejects_bad_widths() -> serde_json::Result<()> {
        for value in [None, Some(159), Some(160), Some(224), Some(480), Some(481)] {
            let session = Session { places_width: value, ..Session::default() };
            let mut read: Session = serde_json::from_slice(&serde_json::to_vec(&session)?)?;
            read.validate();
            assert_eq!(read.places_width, value.filter(|v| (160..=480).contains(v)));
        }
        Ok(())
    }
}
