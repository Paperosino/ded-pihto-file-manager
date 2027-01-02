//! Journal timestamp formatting.
use crate::journal::JournalError;

pub(crate) fn format_timestamp(now: std::time::Duration) -> Result<String, JournalError> {
    let seconds = libc::time_t::try_from(now.as_secs()).map_err(|_| JournalError::Clock)?;
    let result =
        time::OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| JournalError::Clock)?;
    let year = result.year();
    if !(1970..=9999).contains(&year) {
        return Err(JournalError::Clock);
    }
    Ok(format!(
        "{year:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        u8::from(result.month()),
        result.day(),
        result.hour(),
        result.minute(),
        result.second(),
        now.subsec_millis()
    ))
}
