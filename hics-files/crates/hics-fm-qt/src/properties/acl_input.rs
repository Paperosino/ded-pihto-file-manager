pub(super) fn parse_acl_entries(text: &str) -> Option<Vec<hics_fm_vfs::AclEntry>> {
    if text.trim().is_empty() {
        return Some(Vec::new());
    }
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let rows = value.as_array()?;
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let tag = u16::try_from(row.get("tag")?.as_u64()?).ok()?;
        if !matches!(tag, 0x01 | 0x02 | 0x04 | 0x08 | 0x10 | 0x20) {
            return None;
        }
        let id = match row.get("id") {
            None | Some(serde_json::Value::Null) => None,
            Some(value) => Some(u32::try_from(value.as_u64()?).ok()?),
        };
        let permissions = u16::try_from(row.get("permissions")?.as_u64()?).ok()?;
        if permissions > 7 {
            return None;
        }
        if matches!(tag, 0x02 | 0x08) != id.is_some() {
            return None;
        }
        entries.push(hics_fm_vfs::AclEntry { tag, id, permissions });
    }
    Some(entries)
}
