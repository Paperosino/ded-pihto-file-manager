//! folder key bytes tests module (tests).
use super::*;
#[test]
fn raw_names_and_display_replacement_have_distinct_preference_keys()
-> Result<(), Box<dyn std::error::Error>> {
    let raw = Uri::from_absolute_bytes(b"/tmp/name-\xff")?;
    let unicode = Uri::from_absolute_bytes("/tmp/name-�".as_bytes())?;
    let literal_escape = Uri::from_absolute_bytes(b"/tmp/name-%FF")?;
    let raw_key = folder_state_key(&raw).0;
    assert_ne!(raw_key, folder_state_key(&unicode).0);
    assert_ne!(raw_key, folder_state_key(&literal_escape).0);
    assert_eq!(Uri::parse(&raw_key)?.local_bytes(), b"/tmp/name-\xff");
    Ok(())
}
