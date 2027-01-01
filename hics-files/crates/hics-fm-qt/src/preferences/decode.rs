//! Decode for preferences.
use super::*;

pub(super) fn decode(bytes: &[u8]) -> Result<DocumentMut, Failure> {
    let text = std::str::from_utf8(bytes).map_err(|error| Failure::new("invalid", error))?;
    let document = text.parse::<DocumentMut>().map_err(|error| {
        Failure::new("invalid", format!("TOML syntax error at {:?}", error.span()))
    })?;
    if document.get("version").and_then(toml_edit::Item::as_integer) != Some(1) {
        return Err(Failure::new("version", "unsupported or missing config version"));
    }
    if let Some(section) = document.get("storage")
        && (section.as_table_like().is_none()
            || section.get("auto_mount_removable").is_some_and(|v| v.as_bool().is_none()))
    {
        return Err(Failure::new("invalid", "storage.auto_mount_removable must be a boolean"));
    }
    if let Some(section) = document.get("telemetry")
        && (section.as_table_like().is_none()
            || section.get("enabled").is_some_and(|v| v.as_bool().is_none()))
    {
        return Err(Failure::new("invalid", "telemetry.enabled must be a boolean"));
    }
    if let Some(ops) = document.get("ops") {
        if ops.as_table_like().is_none() {
            return Err(Failure::new("invalid", "ops must be a TOML table"));
        }
        if let Some(copy) = ops.get("copy") {
            if copy.as_table_like().is_none()
                || copy.get("reflink").is_some_and(|item| item.as_bool().is_none())
            {
                return Err(Failure::new("invalid", "ops.copy.reflink must be a boolean"));
            }
            if copy
                .get("batch_durability")
                .is_some_and(|item| !matches!(item.as_str(), Some("normal" | "strict")))
            {
                return Err(Failure::new(
                    "invalid",
                    "ops.copy.batch_durability must be strict or normal",
                ));
            }
        }
    }
    if let Some(search) = document.get("search") {
        let table = search
            .as_table_like()
            .ok_or_else(|| Failure::new("invalid", "search must be a table"))?;
        if table.get("respect_gitignore").is_some_and(|v| v.as_bool().is_none()) {
            return Err(Failure::new("invalid", "search.respect_gitignore must be a boolean"));
        }
        if let Some(index) = table.get("index") {
            let flags = index
                .as_table_like()
                .ok_or_else(|| Failure::new("invalid", "search.index must be a table"))?;
            if flags.get("enabled").is_some_and(|v| v.as_bool().is_none()) {
                return Err(Failure::new("invalid", "search.index.enabled must be a boolean"));
            }
        }
    }
    if let Some(view) = document.get("view") {
        let Some(table) = view.as_table_like() else {
            return Err(Failure::new("invalid", "view must be a TOML table"));
        };
        if table
            .get("size_units")
            .is_some_and(|item| item.as_str().and_then(SizeUnits::parse).is_none())
        {
            return Err(Failure::new("invalid", "view.size_units must be si, iec or bytes"));
        }
        if table.get("single_click_open").is_some_and(|item| item.as_bool().is_none()) {
            return Err(Failure::new("invalid", "view.single_click_open must be a boolean"));
        }
        if table.get("hover_preview").is_some_and(|item| item.as_bool().is_none()) {
            return Err(Failure::new("invalid", "view.hover_preview must be a boolean"));
        }
        if table
            .get("list_thumbnail_size")
            .is_some_and(|item| !matches!(item.as_integer(), Some(0 | 32 | 48 | 64)))
        {
            return Err(Failure::new(
                "invalid",
                "view.list_thumbnail_size expects 0, 32, 48 or 64",
            ));
        }
        if table.get("row_rules").is_some_and(|item| !matches!(item.as_integer(), Some(0..=31))) {
            return Err(Failure::new("invalid", "view.row_rules expects an integer from 0 to 31"));
        }
        if table.get("icon_caption").is_some_and(|item| !matches!(item.as_integer(), Some(0..=5))) {
            return Err(Failure::new(
                "invalid",
                "view.icon_caption expects an integer from 0 to 5",
            ));
        }
        if table.get("selection_boxes").is_some_and(|item| item.as_bool().is_none()) {
            return Err(Failure::new("invalid", "view.selection_boxes must be a boolean"));
        }
        if table.get("qt_appearance").is_some_and(|item| item.as_bool().is_none()) {
            return Err(Failure::new("invalid", "view.qt_appearance must be a boolean"));
        }
    }
    if let Some(interaction) = document.get("interaction") {
        let Some(table) = interaction.as_table_like() else {
            return Err(Failure::new("invalid", "interaction must be a TOML table"));
        };
        if table
            .get("autoscroll_max_px_s")
            .is_some_and(|item| !matches!(item.as_integer(), Some(40..=2000)))
        {
            return Err(Failure::new(
                "invalid",
                "interaction.autoscroll_max_px_s must be 40..2000",
            ));
        }
        if table
            .get("drag_open_folder_ms")
            .is_some_and(|item| !matches!(item.as_integer(), Some(600..=900)))
        {
            return Err(Failure::new(
                "invalid",
                "interaction.drag_open_folder_ms must be 600..900",
            ));
        }
        if table.get("rename_select_basename_only").is_some_and(|item| item.as_bool().is_none()) {
            return Err(Failure::new(
                "invalid",
                "interaction.rename_select_basename_only must be a boolean",
            ));
        }
    }
    if let Some(a11y) = document.get("a11y") {
        let Some(table) = a11y.as_table_like() else {
            return Err(Failure::new("invalid", "a11y must be a TOML table"));
        };
        if table.get("ui_scale").is_some_and(|item| {
            !item.as_integer().is_some_and(|n| i32::try_from(n).is_ok_and(valid_ui_scale))
        }) {
            return Err(Failure::new(
                "invalid",
                "a11y.ui_scale must be a percentage from 100 to 200 in 25 % steps",
            ));
        }
        if table.get("density").is_some_and(|v| !matches!(v.as_integer(), Some(0..=2))) {
            return Err(Failure::new("invalid", "a11y.density must be 0..2"));
        }
        if table.get("theme_mode").is_some_and(|v| !matches!(v.as_integer(), Some(0..=2))) {
            return Err(Failure::new("invalid", "a11y.theme_mode must be 0..2"));
        }
        for key in ["reduce_motion", "high_contrast", "compact_rows"] {
            if table.get(key).is_some_and(|item| item.as_bool().is_none()) {
                return Err(Failure::new("invalid", format!("a11y.{key} must be a boolean")));
            }
        }
    }
    if document
        .get(FAIL_TTL)
        .is_some_and(|v| v.as_integer().and_then(|n| u32::try_from(n).ok()).is_none())
    {
        return Err(Failure::new(
            "invalid",
            "thumbnail failure lifetime must be an unsigned day count",
        ));
    }
    let namespaced = document.get("org.hics.files.thumbs.cache_limit_mib");
    let nested = document.get("thumbs").and_then(|table| table.get("cache_limit_mib"));
    if (namespaced.is_some() && nested.is_some())
        || namespaced
            .or(nested)
            .is_some_and(|item| !item.as_integer().is_some_and(|n| (64..=8192).contains(&n)))
    {
        return Err(Failure::new(
            "invalid",
            "thumbnail cache budget must be specified once in 64..8192 MiB",
        ));
    }
    if document.get(WRITE_ALL).is_some_and(|v| v.as_bool().is_none()) {
        return Err(Failure::new("invalid", "thumbnail class switch must be a boolean"));
    }
    let namespaced_codec = document.get(L2_CODEC);
    let nested_codec = document.get("thumbs").and_then(|table| table.get("l2_codec"));
    if (namespaced_codec.is_some() && nested_codec.is_some())
        || namespaced_codec
            .or(nested_codec)
            .is_some_and(|item| !matches!(item.as_str(), Some("webp" | "avif")))
    {
        return Err(Failure::new(
            "invalid",
            "thumbnail L2 codec must be specified once as webp or avif",
        ));
    }
    Ok(document)
}

pub(super) fn policies(document: &DocumentMut) -> Policies {
    let a11y = document.get("a11y");
    (
        document
            .get("view")
            .and_then(|table| table.get("single_click_open"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        document
            .get("view")
            .and_then(|table| table.get("hover_preview"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        document
            .get("interaction")
            .and_then(|table| table.get("rename_select_basename_only"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(true),
        document
            .get("interaction")
            .and_then(|table| table.get("autoscroll_max_px_s"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(1200),
        document
            .get("view")
            .and_then(|view| view.get("size_units"))
            .and_then(toml_edit::Item::as_str)
            .and_then(SizeUnits::parse),
        a11y.and_then(|table| table.get("ui_scale"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| valid_ui_scale(*n))
            .unwrap_or(100),
        a11y.and_then(|table| table.get("reduce_motion"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        a11y.and_then(|table| table.get("high_contrast"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        a11y.and_then(|table| table.get("density"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or_else(|| {
                i32::from(
                    a11y.and_then(|t| t.get("compact_rows"))
                        .and_then(toml_edit::Item::as_bool)
                        .unwrap_or(false),
                )
            }),
        a11y.and_then(|table| table.get("theme_mode"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(0),
        document
            .get("interaction")
            .and_then(|t| t.get("drag_open_folder_ms"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(700),
        DesktopPolicy {
            explicit_view_policy: i32::from(
                a11y.is_some_and(|t| t.get("density").is_some() || t.get("compact_rows").is_some()),
            ) | (i32::from(
                document.get("view").is_some_and(|t| t.get("list_thumbnail_size").is_some()),
            ) << 1),
            list_thumbnail_size: document
                .get("view")
                .and_then(|v| v.get("list_thumbnail_size"))
                .and_then(toml_edit::Item::as_integer)
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(0),
            row_rules: document
                .get("view")
                .and_then(|v| v.get("row_rules"))
                .and_then(toml_edit::Item::as_integer)
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(0),
            icon_caption: document
                .get("view")
                .and_then(|v| v.get("icon_caption"))
                .and_then(toml_edit::Item::as_integer)
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(0),
            selection_boxes: document
                .get("view")
                .and_then(|v| v.get("selection_boxes"))
                .and_then(toml_edit::Item::as_bool)
                .unwrap_or(false),
            qt_appearance: document
                .get("view")
                .and_then(|v| v.get("qt_appearance"))
                .and_then(toml_edit::Item::as_bool)
                .unwrap_or(false),
            auto_mount: document
                .get("storage")
                .and_then(|table| table.get("auto_mount_removable"))
                .and_then(toml_edit::Item::as_bool)
                .unwrap_or(false),
            telemetry: document.get("telemetry").and_then(|table| {
                let enabled = table.get("enabled")?.as_bool()?;
                // A legacy true alone never acknowledges this disclosure.
                (!enabled
                    || table.get("consent_version").and_then(toml_edit::Item::as_integer)
                        == Some(1))
                .then_some(enabled)
            }),
        },
    )
}
