//! Size formatting and disk usage (docs/spec/08-metadata.md §13.1, REQ-META-003/004).
//!
//! Two numbers describe a file's size and they are not the same number:
//!
//! * the *logical size* is how many bytes the file appears to hold;
//! * the *disk usage* is how many blocks it actually occupies.
//!
//! For an ordinary file they nearly agree. For a sparse file — a virtual machine image, a
//! database file, anything written at an offset — the logical size can be terabytes while
//! the disk holds a few megabytes. Showing only the first number makes a user think their
//! disk is full when it is not; showing only the second makes a copy look far smaller than
//! the data it represents. Both are shown, and the divergence is called out.
use std::os::unix::fs::MetadataExt;

/// Which unit system sizes are shown in (§13.1 `view.size_units`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SizeUnit {
    /// Powers of 1024, explicitly selected IEC units.
    Iec,
    /// Powers of 1000, the default for new configurations.
    Si,
    /// Plain bytes.
    Bytes,
}

/// How sizes are rendered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SizeFormat {
    /// Unit system.
    pub unit: SizeUnit,
    /// Whether the fractional separator is a comma, which the `ru-RU` locale uses.
    pub decimal_comma: bool,
}

impl Default for SizeFormat {
    fn default() -> Self {
        Self { unit: SizeUnit::Si, decimal_comma: false }
    }
}

impl SizeFormat {
    /// Technical representation using international unit symbols.
    /// The GUI supplies its own translated unit labels.
    #[must_use]
    pub fn format(self, bytes: u64) -> String {
        match self.unit {
            SizeUnit::Iec => {
                self.format_with_units(bytes, ["B", "KiB", "MiB", "GiB", "TiB", "PiB"])
            },
            SizeUnit::Si | SizeUnit::Bytes => {
                self.format_with_units(bytes, ["B", "kB", "MB", "GB", "TB", "PB"])
            },
        }
    }

    /// Format with caller-provided unit symbols from bytes through peta or pebi.
    #[must_use]
    pub fn format_with_units(self, bytes: u64, units: [&str; 6]) -> String {
        if bytes == 0 || self.unit == SizeUnit::Bytes {
            return format!("{bytes}\u{00A0}{}", units[0]);
        }
        let divisor = match self.unit {
            SizeUnit::Iec => 1024.0,
            SizeUnit::Si | SizeUnit::Bytes => 1000.0,
        };
        // Integer arithmetic while the value remains a whole number of units would be more
        // faithful, but the specification's own examples (`1,54 кБ`) are decimal, and the
        // three-significant-digit rule hides the float's imprecision at these magnitudes.
        #[allow(clippy::cast_precision_loss)]
        let mut value = bytes as f64;
        let mut index = 0usize;
        while value >= divisor && index + 1 < units.len() {
            value /= divisor;
            index += 1;
        }
        let text = if value >= 100.0 {
            format!("{value:.0}")
        } else if value >= 10.0 {
            format!("{value:.1}")
        } else {
            format!("{value:.2}")
        };
        // Trailing zeros are dropped: the specification's own example is `1,5 КиБ`, not
        // `1,50 КиБ`, and `2,00 КиБ` would read as more precise than the data allows.
        let text = if text.contains('.') {
            let trimmed = text.trim_end_matches('0').trim_end_matches('.');
            trimmed.to_owned()
        } else {
            text
        };
        let text = if self.decimal_comma { text.replace('.', ",") } else { text };
        format!("{text}\u{00A0}{}", units.get(index).copied().unwrap_or(units[0]))
    }

    /// The zero form, which never carries a decimal part.
    #[must_use]
    pub fn zero(self) -> String {
        self.format(0)
    }

    /// The exact byte count for a tooltip (§13.1 rule 4), regardless of the setting.
    #[must_use]
    pub fn exact(self, bytes: u64) -> String {
        format!("{bytes} B")
    }
}

/// How much of a file is really on disk, and whether it is sparse (REQ-META-004).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiskUsage {
    /// Logical size in bytes, as `st_size` reports it.
    pub logical: u64,
    /// Blocks actually allocated, in bytes (`st_blocks * 512`).
    pub allocated: u64,
}

impl DiskUsage {
    /// Read the two numbers for `metadata`.
    #[must_use]
    pub fn of(metadata: &std::fs::Metadata) -> Self {
        Self { logical: metadata.size(), allocated: metadata.blocks().saturating_mul(512) }
    }

    /// Whether the file occupies noticeably less than it appears to.
    ///
    /// A small difference is normal: every file is rounded up to a block, and a filesystem
    /// may store metadata inline. Sparse is a property of the *data*, so the comparison
    /// allows a block of slack rather than demanding an exact match.
    #[must_use]
    pub fn is_sparse(&self) -> bool {
        const SLACK: u64 = 4096;
        self.logical > self.allocated.saturating_add(SLACK)
    }

    /// The saving, in bytes, when the file is sparse; zero otherwise.
    #[must_use]
    pub fn saving(&self) -> u64 {
        if self.is_sparse() { self.logical.saturating_sub(self.allocated) } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    const IEC: SizeFormat = SizeFormat { unit: SizeUnit::Iec, decimal_comma: false };
    const IEC_RU: SizeFormat = SizeFormat { unit: SizeUnit::Iec, decimal_comma: true };

    fn localized(style: SizeFormat, bytes: u64) -> String {
        let labels = match style.unit {
            SizeUnit::Iec => ["Б", "КиБ", "МиБ", "ГиБ", "ТиБ", "ПиБ"],
            SizeUnit::Si | SizeUnit::Bytes => ["Б", "кБ", "МБ", "ГБ", "ТБ", "ПБ"],
        };
        style.format_with_units(bytes, labels)
    }

    #[test]
    fn unit_labels_are_supplied_by_the_consumer() {
        assert_eq!(IEC.format(1536), "1.5\u{00A0}KiB");
        assert_eq!(IEC.zero(), "0\u{00A0}B");
        assert_eq!(IEC.format_with_units(1536, ["a", "b", "c", "d", "e", "f"]), "1.5\u{00A0}b");
    }

    /// The specification states four examples; they are the oracle for this formatter.
    #[test]
    fn the_specification_examples_match() {
        assert_eq!(localized(IEC_RU, 1536), "1,5\u{00A0}КиБ");
        // 12,4 МиБ
        assert_eq!(localized(IEC_RU, (12 * 1024 + 410) * 1024), "12,4\u{00A0}МиБ");
        // 934 КиБ
        assert_eq!(localized(IEC_RU, 934 * 1024), "934\u{00A0}КиБ");
        // 1,02 ГиБ
        assert_eq!(localized(IEC_RU, 1095216660), "1,02\u{00A0}ГиБ");
        // The table's other two rows.
        assert_eq!(
            localized(SizeFormat { unit: SizeUnit::Si, decimal_comma: true }, 1536),
            "1,54\u{00A0}кБ"
        );
        assert_eq!(
            localized(SizeFormat { unit: SizeUnit::Bytes, decimal_comma: false }, 1536),
            "1536\u{00A0}Б"
        );
    }

    /// Trailing zeros are dropped: a value that is exactly a whole number of units is
    /// shown without decimals, and one decimal is enough at that magnitude.
    #[test]
    fn precision_stops_at_significant_digits() {
        assert_eq!(localized(IEC, 1024), "1\u{00A0}КиБ");
        assert_eq!(localized(IEC, 10 * 1024), "10\u{00A0}КиБ");
        assert_eq!(localized(IEC, 100 * 1024), "100\u{00A0}КиБ");
        assert_eq!(localized(IEC, 1024 * 1024), "1\u{00A0}МиБ");
        // 1.5 KiB keeps one decimal.
        assert_eq!(localized(IEC, 1536), "1.5\u{00A0}КиБ");
    }

    /// Rule 3: the separator before the unit is a non-breaking space, so a size never
    /// wraps between its number and its unit.
    #[test]
    fn the_unit_is_separated_by_a_non_breaking_space() {
        for value in [0u64, 1, 1536, 1024 * 1024 * 1024] {
            let text = localized(IEC, value);
            assert!(text.contains('\u{00A0}'), "{text:?} must use a non-breaking space");
            assert!(!text.contains(' '), "{text:?} must not use a plain space");
        }
    }

    #[test]
    fn default_decimal_and_explicit_binary_units_have_distinct_thresholds() {
        let si = SizeFormat { decimal_comma: true, ..SizeFormat::default() };
        assert_eq!(localized(si, 1000), "1\u{a0}кБ");
        assert_eq!(localized(si, 1_000_000), "1\u{a0}МБ");
        assert_eq!(localized(IEC_RU, 1024), "1\u{a0}КиБ");
        assert_eq!(localized(IEC_RU, 1_048_576), "1\u{a0}МиБ");
    }

    #[test]
    fn zero_has_no_decimals() {
        assert_eq!(localized(IEC, 0), "0\u{00A0}Б");
        assert_eq!(localized(IEC_RU, 0), "0\u{00A0}Б");
    }

    /// Rule 4: exact bytes are always available for a tooltip.
    #[test]
    fn the_exact_byte_count_is_always_available() {
        assert_eq!(IEC.exact(1536), "1536 B");
        assert_eq!(SizeFormat { unit: SizeUnit::Bytes, decimal_comma: true }.exact(0), "0 B");
    }

    /// A sparse file reports far more logical size than it occupies.
    #[test]
    fn a_sparse_file_is_detected_and_the_saving_is_reported() -> Result<(), std::io::Error> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("sparse.img");
        let mut file = std::fs::File::create(&path)?;
        // Eight megabytes of hole with four bytes of data at the end.
        file.seek(SeekFrom::Start(8 * 1024 * 1024))?;
        file.write_all(b"data")?;
        file.sync_all()?;
        drop(file);
        let usage = DiskUsage::of(&std::fs::metadata(&path)?);
        assert!(usage.logical >= 8 * 1024 * 1024, "the logical size is the hole plus data");
        assert!(usage.allocated < usage.logical / 4, "a hole occupies almost nothing: {usage:?}");
        assert!(usage.is_sparse(), "{usage:?}");
        assert!(usage.saving() > 0, "logical hole did not yield positive savings: {usage:?}");
        Ok(())
    }

    /// An ordinary file is not sparse even though its allocation is rounded up.
    #[test]
    fn an_ordinary_file_is_not_sparse() -> Result<(), std::io::Error> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("plain.bin");
        std::fs::write(&path, vec![7u8; 64 * 1024])?;
        let usage = DiskUsage::of(&std::fs::metadata(&path)?);
        assert_eq!(usage.logical, 64 * 1024);
        assert!(!usage.is_sparse(), "{usage:?}");
        assert_eq!(usage.saving(), 0);
        Ok(())
    }

    /// The slack: a tiny file rounded up to a block must not be called sparse.
    #[test]
    fn a_small_file_with_block_rounding_is_not_sparse() {
        let usage = DiskUsage { logical: 10, allocated: 4096 };
        assert!(!usage.is_sparse(), "block rounding misreported a tiny file as sparse: {usage:?}");
        let real = DiskUsage { logical: 50_000, allocated: 100 };
        assert!(real.is_sparse(), "failed to recognize a sparse allocation: {real:?}");
    }
}
