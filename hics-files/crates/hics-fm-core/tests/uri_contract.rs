//! Stable journal wire format and lexical containment.
use hics_fm_core::{Uri, UriError};
use std::collections::HashSet;

#[test]
fn raw_children_are_not_paths_or_escaped_input() -> Result<(), UriError> {
    let root = Uri::parse("file:///")?;
    for name in [b"".as_slice(), b".", b"..", b"a/b", b"/", b"a\0b"] {
        assert_eq!(root.join(name), Err(UriError::InvalidName), "invalid child {name:?}");
    }
    let dir = root.join(b"dir")?;
    let mut names = HashSet::new();
    for (name, wire) in [
        (b"\xff\xfe".as_slice(), "file:///dir/%FF%FE"),
        (b"%2F ?#", "file:///dir/%252F%20%3F%23"),
        ("é".as_bytes(), "file:///dir/%C3%A9"),
        ("e\u{301}".as_bytes(), "file:///dir/e%CC%81"),
        (b"\n-._~", "file:///dir/%0A-._~"),
    ] {
        let uri = dir.join(name)?;
        assert_eq!(uri.as_str(), wire, "journal encoding for {name:?}");
        assert_eq!(Uri::parse(wire)?, uri, "decode {wire}");
        let copy = uri.clone();
        assert_eq!(uri.as_str().as_ptr(), copy.as_str().as_ptr(), "shared wire storage {wire}");
        assert_eq!(uri.local_bytes().as_ptr(), copy.local_bytes().as_ptr(), "shared bytes {wire}");
        names.insert(copy);
        assert!(names.contains(&Uri::parse(wire)?), "hash lookup {wire}");
    }
    assert_eq!(names.len(), 5, "distinct NFC/NFD and byte names");
    Ok(())
}

#[test]
fn reject_root_underflow_after_decoding() -> Result<(), UriError> {
    for uri in ["file:///../etc", "file:///%2E./etc", "file:///a//./../%2e%2E", "file:////.."] {
        assert_eq!(Uri::parse(uri), Err(UriError::Invalid), "root escape {uri}");
    }
    assert_eq!(
        Uri::parse("file:///link/../x")?.local_bytes(),
        b"/link/../x",
        "symlink-sensitive path"
    );
    Ok(())
}
