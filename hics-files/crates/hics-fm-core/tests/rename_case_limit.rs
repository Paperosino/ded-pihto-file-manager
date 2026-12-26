//! Byte limits apply to the converted target even when the input fits.
use hics_fm_core::{
    BatchMode, BatchRenameItem, BatchRenameSpec, CaseTransform, EntryName, preview_batch_rename,
};

#[test]
fn turkish_uppercase_expansion_uses_final_utf8_byte_count() -> Result<(), Box<dyn std::error::Error>>
{
    let spec = {
        let mut settings = BatchRenameSpec::default();
        settings.mode = BatchMode::Case;
        settings.case = CaseTransform::Upper;
        settings.locale = "tr".into();
        settings
    };
    let mut item = BatchRenameItem {
        max_name_bytes: 1,
        name: EntryName::new(b"i".to_vec())?,
        parent_key: b"parent".to_vec(),
        parent_name: b"parent".to_vec(),
        date: None,
        is_directory: false,
    };
    for (limit, allowed) in [(1, false), (2, true)] {
        item.max_name_bytes = limit;
        let preview = preview_batch_rename(std::slice::from_ref(&item), &spec, &[])?;
        assert_eq!(preview.can_apply, allowed, "i → İ under a {limit}-byte limit");
        if allowed {
            assert_eq!(
                preview.rows[0].new.as_ref().map(EntryName::as_bytes),
                Some("İ".as_bytes()),
                "exact target bytes at the boundary"
            );
        }
    }
    Ok(())
}
