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
    /// Powers of 1024, the default because the file managers we are compared with use it.
    Iec,
    /// Powers of 1000.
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
        Self { unit: SizeUnit::Iec, decimal_comma: false }
    }
}

impl SizeFormat {
    /// Format `bytes` for display.
    ///
    /// §13.1 rule 1: three significant digits, never more than one decimal place except in
    /// the under-10 range, where two decimals keep three significant digits (`1,02 ГиБ`).
    /// Rule 3: a non-breaking space separates the number from the unit.
    #[must_use]
    pub fn format(self, bytes: u64) -> String {
        if bytes == 0 {
            return self.zero();
        }
        let (base, units) = match self.unit {
            SizeUnit::Iec => (1024u64, ["Б", "КиБ", "МиБ", "ГиБ", "ТиБ", "ПиБ"]),
            SizeUnit::Si => (1000u64, ["Б", "кБ", "МБ", "ГБ", "ТБ", "ПБ"]),
            SizeUnit::Bytes => return format!("{bytes}\u{00A0}Б"),
        };
        // Integer arithmetic while the value remains a whole number of units would be more
        // faithful, but the specification's own examples (`1,54 кБ`) are decimal, and the
        // three-significant-digit rule hides the float's imprecision at these magnitudes.
        #[allow(clippy::cast_precision_loss)]
        let mut value = bytes as f64;
        #[allow(clippy::cast_precision_loss)]
        let divisor = base as f64;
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
        format!("{text}\u{00A0}{}", units.get(index).copied().unwrap_or("Б"))
    }

    /// The zero form, which never carries a decimal part.
    #[must_use]
    pub fn zero(self) -> String {
        "0\u{00A0}Б".to_owned()
    }

    /// The exact byte count for a tooltip (§13.1 rule 4), regardless of the setting.
    #[must_use]
    pub fn exact(self, bytes: u64) -> String {
        format!("{bytes} байт")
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
        Self {
            #[allow(clippy::cast_sign_loss)]
            logical: metadata.size(),
            #[allow(clippy::cast_sign_loss)]
            allocated: metadata.blocks().saturating_mul(512),
        }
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

    /// The specification states four examples; they are the oracle for this formatter.
    #[test]
    fn the_specification_examples_match() {
        assert_eq!(IEC_RU.format(1536), "1,5\u{00A0}КиБ");
        // 12,4 МиБ
        assert_eq!(IEC_RU.format((12 * 1024 + 410) * 1024), "12,4\u{00A0}МиБ");
        // 934 КиБ
        assert_eq!(IEC_RU.format(934 * 1024), "934\u{00A0}КиБ");
        // 1,02 ГиБ
        assert_eq!(IEC_RU.format(1095216660), "1,02\u{00A0}ГиБ");
        // The table's other two rows.
        assert_eq!(
            SizeFormat { unit: SizeUnit::Si, decimal_comma: true }.format(1536),
            "1,54\u{00A0}кБ"
        );
        assert_eq!(
            SizeFormat { unit: SizeUnit::Bytes, decimal_comma: false }.format(1536),
            "1536\u{00A0}Б"
        );
    }

    /// Trailing zeros are dropped: a value that is exactly a whole number of units is
    /// shown without decimals, and one decimal is enough at that magnitude.
    #[test]
    fn precision_stops_at_significant_digits() {
        assert_eq!(IEC.format(1024), "1\u{00A0}КиБ");
        assert_eq!(IEC.format(10 * 1024), "10\u{00A0}КиБ");
        assert_eq!(IEC.format(100 * 1024), "100\u{00A0}КиБ");
        assert_eq!(IEC.format(1024 * 1024), "1\u{00A0}МиБ");
        // 1.5 KiB keeps one decimal.
        assert_eq!(IEC.format(1536), "1.5\u{00A0}КиБ");
    }

    /// Rule 3: the separator before the unit is a non-breaking space, so a size never
    /// wraps between its number and its unit.
    #[test]
    fn the_unit_is_separated_by_a_non_breaking_space() {
        for value in [0u64, 1, 1536, 1024 * 1024 * 1024] {
            let text = IEC.format(value);
            assert!(text.contains('\u{00A0}'), "{text:?} must use a non-breaking space");
            assert!(!text.contains(' '), "{text:?} must not use a plain space");
        }
    }

    #[test]
    fn zero_has_no_decimals() {
        assert_eq!(IEC.format(0), "0\u{00A0}Б");
        assert_eq!(IEC_RU.format(0), "0\u{00A0}Б");
    }

    /// Rule 4: exact bytes are always available for a tooltip.
    #[test]
    fn the_exact_byte_count_is_always_available() {
        assert_eq!(IEC.exact(1536), "1536 байт");
        assert_eq!(SizeFormat { unit: SizeUnit::Bytes, decimal_comma: true }.exact(0), "0 байт");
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
        assert!(usage.saving() > 0);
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
        assert!(!usage.is_sparse());
        let real = DiskUsage { logical: 50_000, allocated: 100 };
        assert!(real.is_sparse());
    }
}
