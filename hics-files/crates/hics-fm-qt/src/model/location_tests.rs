use super::*;
#[test]
fn reusable_locations_preserve_raw_bytes_and_escape_controls()
-> Result<(), Box<dyn std::error::Error>> {
    for path in [b"/folder-\xff\n".as_slice(), b"/line\nbreak", b"/tab\tname"] {
        let uri = Uri::from_absolute_bytes(path)?;
        assert_eq!(
            location_text(&uri),
            uri.as_str(),
            "a path with control bytes must fall back to the URI form"
        );
        assert_eq!(
            Uri::parse(location_text(&uri))?.local_bytes(),
            path,
            "the shown location must parse back to the exact path bytes"
        );
        assert!(
            !location_text(&uri).chars().any(char::is_control),
            "the address bar must never contain a raw control character: {:?}",
            location_text(&uri)
        );
    }
    let normal = Uri::from_absolute_bytes("/Новая папка/100%".as_bytes())?;
    assert_eq!(
        location_text(&normal),
        "/Новая папка/100%",
        "a printable path is shown as itself, not percent-encoded"
    );
    Ok(())
}
