//! location tests module (tests).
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

#[test]
fn parent_and_label_preserve_raw_names_without_decoding_as_utf8()
-> Result<(), Box<dyn std::error::Error>> {
    let uri = canonical_location_uri("file:///a%FF/100%25%20b/")?;
    let parent = navigation::parent_of(&uri).ok_or("missing parent")?;
    assert_eq!(parent.as_str(), "file:///a%FF");
    assert_eq!(navigation::folder_label_for(&uri), "100% b");
    assert_eq!(
        navigation::folder_label_for(&parent),
        hics_fm_core::EntryName::new(b"a\xff".to_vec())?.display_one_line()
    );
    let root = navigation::parent_of(&parent).ok_or("missing root")?;
    assert_eq!(navigation::parent_of(&root), None);
    assert_eq!(navigation::folder_label_for(&root), "/");
    assert_eq!(
        navigation::child_from_home(parent.clone(), "~/x //%2F")
            .ok_or("lost literal name")?
            .as_str(),
        "file:///a%FF/x%20/%252F"
    );
    for bad in ["~/..", "~/a/./b", "/tmp", "~user", "~/a\0"] {
        assert_eq!(
            navigation::child_from_home(parent.clone(), bad),
            None,
            "invalid Home shortcut {bad:?}"
        );
    }
    Ok(())
}

#[test]
fn crumbs_keep_duplicate_names_and_literal_percent_segments_distinct()
-> Result<(), Box<dyn std::error::Error>> {
    let uri = canonical_location_uri("file:///a%FF/x/x/%252F/")?;
    let labels = navigation::crumb_labels_for(&uri);
    assert_eq!(&labels[..3], ["%2F", "x", "x"]);
    assert_eq!(labels.len(), 5);
    for (levels, expected) in
        [(1, "file:///a%FF/x/x"), (2, "file:///a%FF/x"), (3, "file:///a%FF"), (4, "file:///")]
    {
        let parent = navigation::ancestor_at(&uri, levels).ok_or("lost ancestor")?;
        assert_eq!(parent.as_str(), expected, "parent {levels} for {uri:?}");
    }
    for levels in [-1, 5, i32::MAX] {
        assert_eq!(
            navigation::ancestor_at(&uri, levels),
            None,
            "invalid depth {levels} for {uri:?}"
        );
    }
    Ok(())
}
