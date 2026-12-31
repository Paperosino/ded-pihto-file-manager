//! Pure, lossless batch-rename preview. No filesystem access or clock reads.
use crate::EntryName;
use regex::bytes::{Regex, RegexBuilder};
use std::collections::{HashMap, HashSet};

const MAX_TEXT: usize = 16 * 1024;
const MAX_OUTPUT: usize = 64 * 1024;

#[derive(Clone, Debug)]
/// One selected entry; callers supply display order and metadata.
pub struct BatchRenameItem {
    /// Parent-specific byte limit, including generated collision suffixes.
    pub max_name_bytes: usize,
    /// Raw source entry name.
    pub name: EntryName,
    /// Opaque raw parent identity, matching occupied-entry keys.
    pub parent_key: Vec<u8>,
    /// Raw basename of the parent for the parent token.
    pub parent_name: Vec<u8>,
    /// Optional modification date in YYYY-MM-DD form.
    pub date: Option<String>,
    /// Directories never split into stem and extension.
    pub is_directory: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
/// Primary filename transformation.
#[non_exhaustive]
pub enum BatchMode {
    #[default]
    /// Expand filename tokens.
    Pattern,
    /// Replace literal text or regex matches.
    FindReplace,
    /// Replace with a sequence value.
    Numbering,
    /// Retain the selected portion before case or transliteration.
    Case,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
/// Portion of the filename transformed; directories have no extension.
#[non_exhaustive]
pub enum RenameScope {
    #[default]
    /// Transform the stem and preserve the raw extension separator.
    Name,
    /// Transform the extension.
    Ext,
    /// Transform the complete name.
    Both,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
/// Locale-aware ICU case mapping.
#[non_exhaustive]
pub enum CaseTransform {
    #[default]
    /// Preserve case.
    None,
    /// Uppercase.
    Upper,
    /// Lowercase.
    Lower,
    /// Capitalize words.
    Title,
    /// Capitalize sentences and lowercase other letters.
    Sentence,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
/// How conflicting targets are handled.
#[non_exhaustive]
pub enum ConflictStrategy {
    #[default]
    /// Leave collisions unresolved and disable Apply.
    Block,
    /// Add numeric suffixes until the final namespace is unique.
    Suffix,
    /// Exclude conflicts, repeating until remaining targets are valid.
    Exclude,
}
#[derive(Clone, Debug)]
/// Checked signed arithmetic progression in display order.
#[non_exhaustive]
pub struct Numbering {
    /// First sequence value.
    pub start: i64,
    /// Signed difference between consecutive values.
    pub step: i64,
    /// Minimum formatted width, including a negative sign.
    pub padding: usize,
    /// Assign sequence values from the final displayed item backwards.
    pub reverse: bool,
}
#[derive(Clone, Debug)]
/// Pure batch rename instructions.
///
/// Compare reverse numbering with a search-and-replace preview.
///
/// ```
/// use hics_fm_core::{BatchMode, BatchRenameItem, BatchRenameSpec, EntryName, preview_batch_rename};
/// let item = |name: &str| BatchRenameItem {
///     name: EntryName::new(name.as_bytes().to_vec()).unwrap(), max_name_bytes: 255,
///     parent_key: b"/docs".to_vec(), parent_name: b"docs".to_vec(), date: None, is_directory: false,
/// };
/// let files = [item("old-a"), item("old-b")];
/// let mut rule = BatchRenameSpec::default();
/// rule.mode = BatchMode::Pattern;
/// rule.pattern = "draft-{n:03}".into();
/// rule.numbering.start = 2;
/// rule.numbering.step = 3;
/// rule.numbering.reverse = true;
/// let numbered = preview_batch_rename(&files, &rule, &[]).unwrap();
/// assert_eq!(numbered.rows[0].new.as_ref().unwrap().as_bytes(), b"draft-005");
/// rule.mode = BatchMode::FindReplace;
/// rule.find = "^old".into();
/// rule.replacement = "new".into();
/// rule.regex = true;
/// rule.translit = false;
/// let replaced = preview_batch_rename(&files, &rule, &[]).unwrap();
/// assert_eq!(replaced.rows[1].new.as_ref().unwrap().as_bytes(), b"new-b");
/// ```
#[non_exhaustive]
pub struct BatchRenameSpec {
    /// Primary transformation.
    pub mode: BatchMode,
    /// Template with documented filename tokens.
    pub pattern: String,
    /// Literal search text or byte-regex pattern.
    pub find: String,
    /// Literal replacement or regex replacement containing captures.
    pub replacement: String,
    /// Interpret find as a bounded bytes regex.
    pub regex: bool,
    /// Sequence and padding settings.
    pub numbering: Numbering,
    /// Case mapping applied after the primary transformation.
    pub case: CaseTransform,
    /// Apply the fixed Russian table, then ICU transliteration.
    pub translit: bool,
    /// Filename portion to replace.
    pub apply_to: RenameScope,
    /// ICU locale identifier; empty selects the system ICU default.
    pub locale: String,
    /// Conflict handling; transliteration defaults to suffixes.
    pub conflict_strategy: ConflictStrategy,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Outcome for one preview row.
#[non_exhaustive]
pub enum BatchVerdict {
    /// Proposed name differs from the source.
    Changed,
    /// Name is unchanged and excluded from operations.
    Unchanged,
    /// Target collides with another final entry.
    Conflict,
    /// Conflict policy excluded this entry.
    Excluded,
    /// Transformation failed.
    Error,
}
#[derive(Clone, Debug)]
/// Lossless old and proposed names with an explicit outcome.
pub struct BatchPreviewRow {
    /// Original raw entry name.
    pub old: EntryName,
    /// Proposed raw name; absent on transformation failure.
    pub new: Option<EntryName>,
    /// Row outcome.
    pub verdict: BatchVerdict,
    /// Technical failure or conflict explanation.
    pub error: Option<String>,
}
#[derive(Clone, Debug)]
/// Complete preview in input order.
pub struct BatchPreview {
    /// Rows in the supplied display order.
    pub rows: Vec<BatchPreviewRow>,
    /// Number of rows retaining the original name.
    pub unchanged: usize,
    /// Indices of unresolved conflicting rows.
    pub conflicts: Vec<usize>,
    /// True only with changed entries and no errors or unresolved conflicts.
    pub can_apply: bool,
}
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
/// Invalid batch specification or duplicate source identity.
pub struct BatchRenameError(#[doc = "Stable diagnostic key."] pub String);
type Key<'a> = (&'a [u8], &'a [u8]);
impl Default for Numbering {
    fn default() -> Self {
        Self { start: 1, step: 1, padding: 0, reverse: false }
    }
}
impl Default for BatchRenameSpec {
    fn default() -> Self {
        Self {
            mode: BatchMode::Pattern,
            pattern: "{name}".into(),
            find: String::new(),
            replacement: String::new(),
            regex: false,
            numbering: Numbering::default(),
            case: CaseTransform::None,
            translit: false,
            apply_to: RenameScope::Name,
            locale: String::new(),
            conflict_strategy: ConflictStrategy::Block,
        }
    }
}
fn parts(bytes: &[u8], directory: bool) -> (&[u8], &[u8]) {
    let split =
        (!directory).then(|| bytes.iter().rposition(|b| *b == b'.')).flatten().filter(|p| *p > 0);
    split
        .and_then(|p| bytes.split_at_checked(p))
        .and_then(|(name, tail)| tail.strip_prefix(b".").map(|ext| (name, ext)))
        .unwrap_or((bytes, &[]))
}
fn number(spec: &Numbering, index: usize, count: usize) -> Result<i64, String> {
    let position = if spec.reverse { count - 1 - index } else { index };
    let position = i64::try_from(position).map_err(|_| "rename.number_overflow")?;
    spec.step
        .checked_mul(position)
        .and_then(|n| spec.start.checked_add(n))
        .ok_or_else(|| "rename.number_overflow".into())
}
fn padded(n: i64, width: usize) -> String {
    format!("{n:0width$}")
}
fn positive_decimal(bytes: &[u8]) -> Option<usize> {
    if !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse().ok().filter(|v| *v > 0)
}

/// Inclusive, one-based range of displayed graphemes. Raw names remain usable
/// with the unsliced tokens and never pass through a lossy conversion.
fn name_range<'a>(input: &'a [u8], range: &[u8]) -> Result<&'a [u8], &'static str> {
    use unicode_segmentation::UnicodeSegmentation;
    const BAD: &str = "rename.invalid_range";
    let mut bounds = range.splitn(2, |b| *b == b'-');
    let start = positive_decimal(bounds.next().ok_or(BAD)?).ok_or(BAD)?;
    let end = positive_decimal(bounds.next().ok_or(BAD)?).ok_or(BAD)?;
    if start > end || end > input.len() {
        return Err(BAD);
    }
    let text = std::str::from_utf8(input).map_err(|_| "rename.utf8_required")?;
    let mut first = 0;
    for (i, (offset, cluster)) in text.grapheme_indices(true).enumerate() {
        if i + 1 == start {
            first = offset;
        }
        if i + 1 == end {
            return input.get(first..offset + cluster.len()).ok_or(BAD);
        }
    }
    Err(BAD)
}

/// Per-file facts captured outside the pure rename planner. Values are data, never templates.
#[derive(Clone, Debug, Default)]
pub struct RenameMetadata {
    /// Local calendar date of capture, not the filesystem modification time.
    pub taken: Option<String>,
    /// Camera model from the image.
    pub camera: Option<String>,
    /// Track number, without the album total.
    pub track: Option<String>,
    /// Performing artist.
    pub artist: Option<String>,
}

fn chain<'a>(
    bytes: &mut Vec<u8>,
    start: usize,
    operations: impl Iterator<Item = &'a [u8]>,
    locale: &str,
) -> Result<(), String> {
    for (index, op) in operations.enumerate() {
        if index >= 8 {
            return Err("rename.expansion_limit".into());
        }
        let value = std::str::from_utf8(bytes.get(start..).ok_or("rename.transform_failed")?)
            .map_err(|_| "rename.utf8_required")?;
        let result = match op {
            b"trim" => value.trim().to_owned(),
            b"slug" => value.split_whitespace().collect::<Vec<_>>().join("-"),
            b"upper" | b"lower" | b"title" | b"translit" => {
                let mode = match op {
                    b"upper" => 1,
                    b"lower" => 2,
                    b"title" => 3,
                    _ => 0,
                };
                hics_fm_unicode::rename_transform(value, locale, mode, op == b"translit")
                    .map_err(|_| "rename.transform_failed")?
            },
            _ => return Err("rename.unknown_token".into()),
        };
        if result.is_empty() {
            return Err("rename.empty".into());
        }
        bytes.truncate(start);
        bytes.extend(result.bytes());
        if bytes.len() > MAX_OUTPUT {
            return Err("rename.expansion_limit".into());
        }
    }
    Ok(())
}

fn pattern(
    item: &BatchRenameItem,
    spec: &BatchRenameSpec,
    n: i64,
    facts: Option<&RenameMetadata>,
) -> Result<Vec<u8>, String> {
    let (name, ext) = parts(item.name.as_bytes(), item.is_directory);
    let source = spec.pattern.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&byte) = source.get(i) {
        match byte {
            b'#' => {
                let start = i;
                while source.get(i) == Some(&b'#') {
                    i += 1;
                }
                out.extend(padded(n, i - start).bytes());
            },
            b'%' if source.get(i + 1) == Some(&b'd') => {
                out.extend(n.to_string().bytes());
                i += 2;
            },
            b'{' if source.get(i + 1) == Some(&b'{') => {
                out.push(b'{');
                i += 2;
            },
            b'}' if source.get(i + 1) == Some(&b'}') => {
                out.push(b'}');
                i += 2;
            },
            b'{' => {
                let end = source
                    .get(i + 1..)
                    .ok_or("rename.unclosed_token")?
                    .iter()
                    .position(|b| *b == b'}')
                    .map(|p| i + 1 + p)
                    .ok_or("rename.unclosed_token")?;
                let mut tokens =
                    source.get(i + 1..end).ok_or("rename.unclosed_token")?.split(|b| *b == b'|');
                let start = out.len();
                match tokens.next().ok_or("rename.unknown_token")? {
                    key @ (b"taken" | b"camera" | b"track" | b"artist") => {
                        let (field, missing) = match key {
                            b"taken" => {
                                (facts.and_then(|m| m.taken.as_deref()), "rename.taken_missing")
                            },
                            b"camera" => {
                                (facts.and_then(|m| m.camera.as_deref()), "rename.camera_missing")
                            },
                            b"track" => {
                                (facts.and_then(|m| m.track.as_deref()), "rename.track_missing")
                            },
                            _ => (facts.and_then(|m| m.artist.as_deref()), "rename.artist_missing"),
                        };
                        let value = field.filter(|s| !s.trim().is_empty()).ok_or(missing)?;
                        if value.contains('/') || value.chars().any(char::is_control) {
                            return Err("rename.metadata_invalid".into());
                        }
                        out.extend(value.bytes());
                    },
                    b"name" => out.extend_from_slice(name),
                    b"ext" => out.extend_from_slice(ext),
                    [b'n', b':', b'0', digits @ ..] => {
                        let width = positive_decimal(digits)
                            .filter(|n| *n <= 128)
                            .ok_or("rename.invalid_width")?;
                        out.extend(padded(n, width).bytes());
                    },
                    [b'n', b'a', b'm', b'e', b':', range @ ..] => {
                        out.extend_from_slice(name_range(name, range)?)
                    },
                    [b'e', b'x', b't', b':', range @ ..] => {
                        out.extend_from_slice(name_range(ext, range)?)
                    },
                    b"n" => out.extend(n.to_string().bytes()),
                    b"nn" => out.extend(padded(n, spec.numbering.padding.max(2)).bytes()),
                    b"parent" => out.extend_from_slice(&item.parent_name),
                    b"date" => {
                        let date = item.date.as_ref().ok_or("rename.date_missing")?;
                        if date.len() != 10
                            || !date.bytes().enumerate().all(|(i, b)| {
                                if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }
                            })
                        {
                            return Err("rename.date_invalid".into());
                        }
                        out.extend(date.bytes());
                    },
                    _ => return Err("rename.unknown_token".into()),
                }
                chain(&mut out, start, tokens, &spec.locale)?;
                i = end + 1;
            },
            b'}' => return Err("rename.unescaped_brace".into()),
            b => {
                out.push(b);
                i += 1;
            },
        }
        if out.len() > MAX_OUTPUT {
            return Err("rename.expansion_limit".into());
        }
    }
    Ok(out)
}
fn russian(text: &str) -> String {
    const LETTERS: &str = "абвгдеёжзийклмнопрстуфхцчшщъыьэюя";
    const LATIN: [&str; 33] = [
        "a", "b", "v", "g", "d", "e", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r",
        "s", "t", "u", "f", "kh", "ts", "ch", "sh", "shch", "", "y", "", "e", "yu", "ya",
    ];
    let mut out = String::new();
    for ch in text.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        if let Some(index) = LETTERS.chars().position(|c| c == lower) {
            let Some(&replacement) = LATIN.get(index) else {
                out.push(ch);
                continue;
            };
            if ch.is_uppercase() {
                let mut chars = replacement.chars();
                if let Some(first) = chars.next() {
                    out.extend(first.to_uppercase());
                    out.extend(chars);
                }
            } else {
                out.push_str(replacement);
            }
        } else {
            out.push(ch);
        }
    }
    out
}
fn transform(bytes: Vec<u8>, spec: &BatchRenameSpec) -> Result<Vec<u8>, String> {
    if spec.case == CaseTransform::None && !spec.translit {
        return Ok(bytes);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "rename.utf8_required")?;
    let mode = match spec.case {
        CaseTransform::None => 0,
        CaseTransform::Upper => 1,
        CaseTransform::Lower => 2,
        CaseTransform::Title => 3,
        CaseTransform::Sentence => 4,
    };
    let case = hics_fm_unicode::rename_transform(text, &spec.locale, mode, false)
        .map_err(|_| "rename.transform_failed")?;
    let result = if spec.translit {
        hics_fm_unicode::rename_transform(&russian(&case), &spec.locale, 0, true)
            .map_err(|_| "rename.transform_failed")?
    } else {
        case
    };
    if result.is_empty() {
        return Err("rename.empty".into());
    }
    Ok(result.into_bytes())
}
fn candidate(
    item: &BatchRenameItem,
    spec: &BatchRenameSpec,
    regex: Option<&Regex>,
    n: i64,
    facts: Option<&RenameMetadata>,
) -> Result<EntryName, String> {
    let (stem, ext) = parts(item.name.as_bytes(), item.is_directory);
    let input = match spec.apply_to {
        RenameScope::Name => stem,
        RenameScope::Ext => ext,
        RenameScope::Both => item.name.as_bytes(),
    };
    let output = match spec.mode {
        BatchMode::Pattern => pattern(item, spec, n, facts)?,
        BatchMode::Numbering => padded(n, spec.numbering.padding).into_bytes(),
        BatchMode::Case => input.to_vec(),
        BatchMode::FindReplace => {
            if let Some(re) = regex {
                regex_replace(re, input, spec.replacement.as_bytes())?
            } else {
                literal_replace(input, spec.find.as_bytes(), spec.replacement.as_bytes())?
            }
        },
    };
    let output = transform(output, spec)?;
    let has_extension = stem.len() < item.name.as_bytes().len();
    let mut joined = Vec::new();
    match spec.apply_to {
        RenameScope::Name => {
            joined.extend(output);
            if has_extension {
                joined.push(b'.');
                joined.extend_from_slice(ext);
            }
        },
        RenameScope::Ext => {
            joined.extend_from_slice(stem);
            if !output.is_empty() {
                joined.push(b'.');
                joined.extend(output);
            }
        },
        RenameScope::Both => joined = output,
    }
    checked_target(joined, item.max_name_bytes)
}

// Apply the same local component policy to expanded patterns and generated
// collision suffixes. The backend still has the final say on filesystem limits.
fn checked_target(bytes: Vec<u8>, max_name_bytes: usize) -> Result<EntryName, String> {
    if bytes.len() > max_name_bytes {
        return Err("rename.byte_limit".into());
    }
    let name = EntryName::new(bytes).map_err(|e| e.to_string())?;
    if name.contains_bidi_controls() {
        return Err("rename.bidi".into());
    }
    Ok(name)
}
fn literal_replace(input: &[u8], find: &[u8], replacement: &[u8]) -> Result<Vec<u8>, String> {
    if find.is_empty() {
        return Ok(input.to_vec());
    }
    let mut out = Vec::new();
    let mut remaining = input;
    while let Some((&byte, rest)) = remaining.split_first() {
        if let Some(tail) = remaining.strip_prefix(find) {
            out.extend_from_slice(replacement);
            remaining = tail;
        } else {
            out.push(byte);
            remaining = rest;
        }
        if out.len() > MAX_OUTPUT {
            return Err("rename.expansion_limit".into());
        }
    }
    Ok(out)
}
fn regex_replace(re: &Regex, input: &[u8], replacement: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut end = 0;
    for captures in re.captures_iter(input) {
        let Some(found) = captures.get(0) else {
            continue;
        };
        out.extend_from_slice(input.get(end..found.start()).ok_or("rename.regex_invalid")?);
        captures.expand(replacement, &mut out);
        if out.len() > MAX_OUTPUT {
            return Err("rename.expansion_limit".into());
        }
        end = found.end();
    }
    out.extend_from_slice(input.get(end..).ok_or("rename.regex_invalid")?);
    if out.len() > MAX_OUTPUT {
        return Err("rename.expansion_limit".into());
    }
    Ok(out)
}
fn collisions(
    items: &[BatchRenameItem],
    rows: &[BatchPreviewRow],
    occupied: &HashSet<Key<'_>>,
) -> Vec<usize> {
    let mut owners: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, (item, row)) in items.iter().zip(rows).enumerate() {
        let name = if matches!(row.verdict, BatchVerdict::Excluded | BatchVerdict::Error) {
            &item.name
        } else {
            row.new.as_ref().unwrap_or(&item.name)
        };
        owners.entry((&item.parent_key, name.as_bytes())).or_default().push(i);
    }
    let mut conflicts = Vec::new();
    for (key, indices) in owners {
        if indices.len() > 1 || occupied.contains(&key) {
            for i in indices {
                if rows.get(i).is_some_and(|row| row.verdict == BatchVerdict::Changed) {
                    conflicts.push(i);
                }
            }
        }
    }
    conflicts.sort_unstable();
    conflicts
}
/// # Errors: returns an error when the operation fails.
/// Build a preview in the supplied display order. Occupied entries include their raw parent key.
/// Selected source names are released together, allowing cycles. No filesystem mutation occurs.
///
/// Preview a stem-only transformation and catch an excessive numbering width.
///
/// ```
/// use hics_fm_core::{BatchMode, BatchPreview, BatchPreviewRow, BatchRenameError, BatchRenameItem,
///     BatchRenameSpec, BatchVerdict, CaseTransform, ConflictStrategy, EntryName, Numbering,
///     RenameScope, preview_batch_rename};
/// let items = [BatchRenameItem { max_name_bytes: 255, name: EntryName::new(b"a.txt".to_vec()).unwrap(),
///     parent_key: b"/docs".to_vec(), parent_name: b"docs".to_vec(), date: None, is_directory: false }];
/// let mut spec = BatchRenameSpec::default();
/// spec.mode = BatchMode::Case;
/// spec.case = CaseTransform::Upper;
/// spec.apply_to = RenameScope::Name;
/// spec.conflict_strategy = ConflictStrategy::Block;
/// spec.locale = "en".into();
/// let preview: BatchPreview = preview_batch_rename(&items, &spec, &[]).unwrap();
/// assert!(preview.can_apply && preview.conflicts.is_empty());
/// assert_eq!(preview.unchanged, 0);
/// let row: &BatchPreviewRow = &preview.rows[0];
/// assert_eq!(row.verdict, BatchVerdict::Changed);
/// assert!(row.error.is_none());
/// assert_eq!(row.old, items[0].name);
/// assert_eq!(row.new.as_ref().unwrap().as_bytes(), b"A.txt");
/// let mut numbering = Numbering::default();
/// numbering.padding = 129;
/// spec.numbering = numbering;
/// let err: BatchRenameError = preview_batch_rename(&items, &spec, &[]).unwrap_err();
/// assert_eq!(err.0, "rename.spec_limit");
/// ```
pub fn preview_batch_rename(
    items: &[BatchRenameItem],
    spec: &BatchRenameSpec,
    occupied: &[(Vec<u8>, Vec<u8>)],
) -> Result<BatchPreview, BatchRenameError> {
    preview_batch_with_metadata(items, spec, occupied, &[])
}

/// Preview with one metadata record per input in the same frozen order, or none.
pub fn preview_batch_with_metadata(
    items: &[BatchRenameItem],
    spec: &BatchRenameSpec,
    occupied: &[(Vec<u8>, Vec<u8>)],
    facts: &[RenameMetadata],
) -> Result<BatchPreview, BatchRenameError> {
    preview_candidates(items, spec, occupied, facts, None)
}

/// Preview literal components in frozen selection order. No pattern expansion or suffixing.
/// # Errors
/// Returns an error if the table is incomplete or sources are duplicated.
pub fn preview_batch_names(
    items: &[BatchRenameItem],
    names: &[EntryName],
    occupied: &[(Vec<u8>, Vec<u8>)],
) -> Result<BatchPreview, BatchRenameError> {
    if names.len() != items.len() {
        return Err(BatchRenameError("rename.table_invalid".into()));
    }
    preview_candidates(items, &BatchRenameSpec::default(), occupied, &[], Some(names))
}

fn preview_candidates(
    items: &[BatchRenameItem],
    spec: &BatchRenameSpec,
    occupied: &[(Vec<u8>, Vec<u8>)],
    facts: &[RenameMetadata],
    names: Option<&[EntryName]>,
) -> Result<BatchPreview, BatchRenameError> {
    if !facts.is_empty() && facts.len() != items.len() {
        return Err(BatchRenameError("rename.metadata_invalid".into()));
    }
    if spec.numbering.padding > 128
        || [spec.pattern.len(), spec.find.len(), spec.replacement.len(), spec.locale.len()]
            .into_iter()
            .any(|n| n > MAX_TEXT)
    {
        return Err(BatchRenameError("rename.spec_limit".into()));
    }
    let regex = if spec.mode == BatchMode::FindReplace && spec.regex {
        Some(
            RegexBuilder::new(&spec.find)
                .unicode(false)
                .size_limit(1024 * 1024)
                .dfa_size_limit(1024 * 1024)
                .nest_limit(64)
                .build()
                .map_err(|_| BatchRenameError("rename.regex_invalid".into()))?,
        )
    } else {
        None
    };
    let mut sources = HashSet::new();
    for item in items {
        if !sources.insert((item.parent_key.as_slice(), item.name.as_bytes())) {
            return Err(BatchRenameError("rename.duplicate_source".into()));
        }
    }
    let occupied: HashSet<Key> = occupied
        .iter()
        .map(|(parent, name)| (parent.as_slice(), name.as_slice()))
        .filter(|key| !sources.contains(key))
        .collect();
    // PERF: batch/pattern. The returned preview owns the old names.
    let mut rows: Vec<BatchPreviewRow> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let result =
                if item.name.as_bytes().len() > MAX_TEXT || item.parent_name.len() > MAX_TEXT {
                    Err("rename.source_limit".into())
                } else if let Some(names) = names {
                    checked_target(names[i].as_bytes().to_vec(), item.max_name_bytes)
                } else {
                    number(&spec.numbering, i, items.len())
                        .and_then(|n| candidate(item, spec, regex.as_ref(), n, facts.get(i)))
                };
            match result {
                Ok(new) => {
                    let verdict = if new == item.name {
                        BatchVerdict::Unchanged
                    } else {
                        BatchVerdict::Changed
                    };
                    BatchPreviewRow { old: item.name.clone(), new: Some(new), verdict, error: None }
                },
                Err(error) => BatchPreviewRow {
                    old: item.name.clone(),
                    new: None,
                    verdict: BatchVerdict::Error,
                    error: Some(error),
                },
            }
        })
        .collect();
    let strategy = if spec.translit && spec.conflict_strategy == ConflictStrategy::Block {
        ConflictStrategy::Suffix
    } else {
        spec.conflict_strategy
    };
    if strategy == ConflictStrategy::Suffix {
        // PERF: batch/transliteration. Only suffix generation needs mutable owned keys.
        let mut reserved: HashSet<_> =
            occupied.iter().map(|(p, n)| (p.to_vec(), n.to_vec())).collect();
        let mut claimed = reserved.clone();
        for (item, row) in items.iter().zip(&rows) {
            let name = if row.verdict == BatchVerdict::Changed {
                row.new.as_ref().unwrap_or(&item.name)
            } else {
                &item.name
            };
            reserved.insert((item.parent_key.clone(), name.as_bytes().to_vec()));
        }
        for (item, row) in items.iter().zip(&rows) {
            if row.verdict != BatchVerdict::Changed {
                claimed.insert((item.parent_key.clone(), item.name.as_bytes().to_vec()));
            }
        }
        // The claimed set only grows. Never rescan the same suffix range
        // for each duplicate base name in a large group.
        let mut next_suffix = HashMap::new();
        for (item, row) in items.iter().zip(&mut rows) {
            if row.verdict != BatchVerdict::Changed {
                continue;
            }
            let Some(base) = row.new.clone() else {
                continue;
            };
            let key = (item.parent_key.clone(), base.as_bytes().to_vec());
            if claimed.insert(key.clone()) {
                continue;
            }
            let (stem, ext) = parts(base.as_bytes(), item.is_directory);
            let next = next_suffix.entry((key, item.is_directory)).or_insert(2u64);
            loop {
                let counter = *next;
                *next = counter
                    .checked_add(1)
                    .ok_or_else(|| BatchRenameError("rename.suffix_overflow".into()))?;
                let mut bytes = stem.to_vec();
                bytes.extend(
                    if spec.translit { format!("_{counter}") } else { format!(" ({counter})") }
                        .bytes(),
                );
                if stem.len() < base.as_bytes().len() {
                    bytes.push(b'.');
                    bytes.extend_from_slice(ext);
                }
                let key = (item.parent_key.clone(), bytes.clone());
                if !reserved.contains(&key) && !claimed.contains(&key) {
                    match checked_target(bytes, item.max_name_bytes) {
                        Ok(new) => {
                            row.new = Some(new);
                            claimed.insert(key.clone());
                            reserved.insert(key);
                        },
                        Err(e) => {
                            row.new = None;
                            row.verdict = BatchVerdict::Error;
                            row.error = Some(e.to_string());
                        },
                    }
                    break;
                }
            }
        }
    }
    for row in &mut rows {
        if row.verdict == BatchVerdict::Changed && row.new.as_ref() == Some(&row.old) {
            row.verdict = BatchVerdict::Unchanged;
        }
    }
    let mut conflicts = collisions(items, &rows, &occupied);
    if strategy == ConflictStrategy::Exclude {
        while !conflicts.is_empty() {
            for &i in &conflicts {
                let row =
                    rows.get_mut(i).ok_or_else(|| BatchRenameError("rename.conflict".into()))?;
                row.verdict = BatchVerdict::Excluded;
                row.error = Some("rename.excluded".into());
            }
            conflicts = collisions(items, &rows, &occupied);
        }
    } else {
        for &i in &conflicts {
            let row = rows.get_mut(i).ok_or_else(|| BatchRenameError("rename.conflict".into()))?;
            row.verdict = BatchVerdict::Conflict;
            row.error = Some("rename.conflict".into());
        }
    }
    let unchanged = rows.iter().filter(|r| r.verdict == BatchVerdict::Unchanged).count();
    let can_apply = conflicts.is_empty()
        && !rows.iter().any(|r| r.verdict == BatchVerdict::Error)
        && rows.iter().any(|r| r.verdict == BatchVerdict::Changed);
    Ok(BatchPreview { rows, unchanged, conflicts, can_apply })
}

#[cfg(test)]
mod tests {
    #[test]
    fn limits_belong_to_the_parent_and_include_suffix_bytes() -> TestResult {
        let mut short = item(b"a.txt")?;
        short.max_name_bytes = 7;
        let mut long = item(b"b.txt")?;
        long.max_name_bytes = 8;
        long.parent_key = b"other".to_vec();
        let spec = BatchRenameSpec { pattern: "яя".into(), ..Default::default() };
        let rows = preview_batch_rename(&[short, long], &spec, &[])?.rows;
        assert_eq!(rows[0].verdict, BatchVerdict::Error, "8 bytes do not fit the first directory");
        assert_eq!(new(&rows[1])?, "яя.txt".as_bytes(), "same target fits second directory");
        let mut x = item(b"a")?;
        x.max_name_bytes = 4;
        let mut y = item(b"b")?;
        y.max_name_bytes = 4;
        let spec = BatchRenameSpec {
            pattern: "x".into(),
            conflict_strategy: ConflictStrategy::Suffix,
            ..Default::default()
        };
        let rows = preview_batch_rename(&[x, y], &spec, &[])?.rows;
        assert_eq!(rows[1].verdict, BatchVerdict::Error, "generated x (2) needs five bytes");
        Ok(())
    }
    #[test]
    fn generated_names_and_suffixes_obey_byte_budget() -> TestResult {
        for (pattern, valid) in
            [("я".repeat(125), true), ("я".repeat(126), false), ("a\u{202e}b".to_string(), false)]
        {
            let p = preview(&[b"x.txt"], BatchRenameSpec { pattern, ..Default::default() })?;
            assert_eq!(p.can_apply, valid);
            if !valid {
                assert_eq!(p.rows[0].verdict, BatchVerdict::Error);
            }
        }
        let p = preview(
            &[b"x.txt", b"y.txt"],
            BatchRenameSpec {
                pattern: "a".repeat(251),
                conflict_strategy: ConflictStrategy::Suffix,
                ..Default::default()
            },
        )?;
        assert!(!p.can_apply, "overlong generated name can be applied");
        assert_eq!(p.rows[1].verdict, BatchVerdict::Error);
        Ok(())
    }

    #[test]
    fn transliteration_reserves_existing_and_planned_names() -> TestResult {
        let items = ["еж.txt", "ёж.txt", "еж_2.txt", "ёж_2.txt"]
            .iter()
            .map(|s| item(s.as_bytes()))
            .collect::<TestResult<Vec<_>>>()?;
        let spec = BatchRenameSpec { mode: BatchMode::Case, translit: true, ..Default::default() };
        for _ in 0..10 {
            let plan = preview_batch_rename(
                &items,
                &spec,
                &[(b"parent-key".to_vec(), b"ezh.txt".to_vec())],
            )?;
            assert!(plan.can_apply, "reserved transliteration suffix failed to resolve conflict");
            for (row, want) in
                plan.rows.iter().zip(["ezh_3.txt", "ezh_4.txt", "ezh_2.txt", "ezh_2_2.txt"])
            {
                assert_eq!(new(row)?, want.as_bytes());
            }
        }
        for source in [b"\xff.txt".as_slice(), "ьъ.txt".as_bytes()] {
            let p = preview(&[source], spec.clone())?;
            assert!(
                !p.can_apply && p.rows[0].new.is_none() && p.rows[0].error.is_some(),
                "invalid transliteration lacks row error or allows apply"
            );
        }
        Ok(())
    }
    use super::*;
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
    #[test]
    fn metadata_tokens_chain_and_reject_unsafe_values() -> TestResult {
        let file = item(b"test.mp3")?;
        let mut spec = BatchRenameSpec::default();
        spec.pattern = "{track}-{artist|trim|lower|slug}".into();
        let mut facts = RenameMetadata {
            track: Some("03".into()),
            artist: Some("  The  {NAME}  ".into()),
            ..Default::default()
        };
        assert_eq!(
            pattern(&file, &spec, 1, Some(&facts))?,
            b"03-the-{name}",
            "no recursive expansion"
        );
        assert!(
            pattern(&file, &spec, 1, None).is_err_and(|e| e == "rename.track_missing"),
            "explicit missing field"
        );
        facts.artist = Some("../bad".into());
        assert!(pattern(&file, &spec, 1, Some(&facts)).is_err(), "untrusted path");
        spec.pattern = "{camera}-{taken}".into();
        facts.camera = Some("A1".into());
        facts.taken = Some("2026-02-01".into());
        let files = [file.clone(), item(b"other.mp3")?];
        let result = preview_batch_with_metadata(&files, &spec, &[], &[facts.clone(), facts])?;
        assert!(!result.can_apply && !result.conflicts.is_empty(), "shared tags collide");
        Ok(())
    }
    fn item(name: &[u8]) -> TestResult<BatchRenameItem> {
        Ok(BatchRenameItem {
            max_name_bytes: 255,
            name: EntryName::new(name.to_vec())?,
            parent_key: b"parent-key".to_vec(),
            parent_name: b"folder".to_vec(),
            date: Some("2026-11-30".into()),
            is_directory: false,
        })
    }
    fn preview(names: &[&[u8]], spec: BatchRenameSpec) -> TestResult<BatchPreview> {
        Ok(preview_batch_rename(
            &names.iter().map(|n| item(n)).collect::<TestResult<Vec<_>>>()?,
            &spec,
            &[],
        )?)
    }
    fn new(row: &BatchPreviewRow) -> TestResult<&[u8]> {
        Ok(row.new.as_ref().ok_or("missing preview name")?.as_bytes())
    }
    #[test]
    fn grammar_twenty_rules_and_invalid_ranges() -> TestResult {
        let file = item("абв.txt".as_bytes())?;
        let spec = BatchRenameSpec::default();
        for (rule, expected) in [
            ("{name}", "абв"),
            ("{ext}", "txt"),
            ("{parent}", "folder"),
            ("{date}", "2026-11-30"),
            ("#", "7"),
            ("##", "07"),
            ("###", "007"),
            ("%d", "7"),
            ("{n}", "7"),
            ("{nn}", "07"),
            ("{n:03}", "007"),
            ("{n:01}", "7"),
            ("{n:05}", "00007"),
            ("{name:1-1}", "а"),
            ("{name:2-3}", "бв"),
            ("{name:1-3}", "абв"),
            ("{ext:1-2}", "tx"),
            ("{{{name}}}", "{абв}"),
            ("{name:3-3}-{n:03}.{ext}", "в-007.txt"),
            ("{parent}/{name}", "folder/абв"),
        ] {
            let rule_spec = BatchRenameSpec { pattern: rule.to_owned(), ..spec.clone() };
            assert_eq!(
                pattern(&file, &rule_spec, 7, None)?,
                expected.as_bytes(),
                "expansion of {rule}"
            );
        }
        let cluster = item("👩‍💻е\u{308}z.txt".as_bytes())?;
        let range = BatchRenameSpec { pattern: "{name:1-2}-{n:03}".into(), ..spec.clone() };
        assert_eq!(
            pattern(&cluster, &range, -3, None)?,
            "👩‍💻е\u{308}--03".as_bytes(),
            "whole clusters and signed width"
        );
        for bad in [
            "{name:0-2}",
            "{name:3-2}",
            "{name:1-4}",
            "{name:-}",
            "{n:00}",
            "{n:0129}",
            "{n:03x}",
            "{parent}/{name}",
        ] {
            let plan =
                preview(&[b"abc.txt"], BatchRenameSpec { pattern: bad.into(), ..spec.clone() })?;
            assert!(!plan.can_apply, "must refuse {bad} before mutation");
            assert_eq!(plan.rows[0].verdict, BatchVerdict::Error, "row error for {bad}");
        }
        let raw = preview(&[b"abc\xff.txt"], range)?;
        assert!(!raw.can_apply, "never slice a lossy display string");
        Ok(())
    }

    #[test]
    fn tokens_escape_order_reverse_and_padding() -> TestResult {
        let spec = BatchRenameSpec {
            pattern: "{{{name}}}-{ext}-#-##-###-%d-{n}-{nn}-{date}-{parent}".into(),
            apply_to: RenameScope::Both,
            ..Default::default()
        };
        let p = preview(&[b"z.txt", b"a.txt"], spec)?;
        assert_eq!(new(&p.rows[1])?, b"{a}-txt-2-02-002-2-2-02-2026-11-30-folder");
        let p = preview(
            &[b"a", b"b"],
            BatchRenameSpec {
                mode: BatchMode::Numbering,
                numbering: Numbering { start: -2, step: 1, padding: 3, reverse: true },
                ..Default::default()
            },
        )?;
        assert_eq!(new(&p.rows[0])?, b"-01");
        assert_eq!(new(&p.rows[1])?, b"-02");
        Ok(())
    }
    #[test]
    fn raw_bytes_scopes_dotfiles_and_directories() -> TestResult {
        let p = preview(
            &[b"raw\xff.txt", b".bashrc", b"a."],
            BatchRenameSpec { pattern: "{name}-#".into(), ..Default::default() },
        )?;
        assert_eq!(new(&p.rows[0])?, b"raw\xff-1.txt");
        assert_eq!(new(&p.rows[1])?, b".bashrc-2");
        assert_eq!(new(&p.rows[2])?, b"a-3.");
        let mut dir = item(b"dir.ext")?;
        dir.is_directory = true;
        let p = preview_batch_rename(
            &[dir],
            &BatchRenameSpec { pattern: "{name}-#".into(), ..Default::default() },
            &[],
        )?;
        assert_eq!(new(&p.rows[0])?, b"dir.ext-1");
        let p = preview(
            &[b"raw\xff.txt"],
            BatchRenameSpec {
                mode: BatchMode::Case,
                case: CaseTransform::Upper,
                ..Default::default()
            },
        )?;
        assert!(!p.can_apply, "invalid byte-scope plan accepted");
        assert_eq!(p.rows[0].verdict, BatchVerdict::Error);
        Ok(())
    }
    #[test]
    fn literal_and_regex_groups() -> TestResult {
        let p = preview(
            &[b"raw\xff.txt"],
            BatchRenameSpec {
                mode: BatchMode::FindReplace,
                find: "raw".into(),
                replacement: "new".into(),
                ..Default::default()
            },
        )?;
        assert_eq!(new(&p.rows[0])?, b"new\xff.txt");
        let p = preview(
            &[b"12-abc.txt"],
            BatchRenameSpec {
                mode: BatchMode::FindReplace,
                find: "([0-9]+)-([a-z]+)".into(),
                replacement: "${2}-${1}".into(),
                regex: true,
                ..Default::default()
            },
        )?;
        assert_eq!(new(&p.rows[0])?, b"abc-12.txt");
        assert!(
            preview_batch_rename(
                &[],
                &BatchRenameSpec {
                    mode: BatchMode::FindReplace,
                    find: "[".into(),
                    regex: true,
                    ..Default::default()
                },
                &[]
            )
            .is_err(),
            "invalid regex accepted"
        );
        Ok(())
    }
    #[test]
    fn sequence_overflow_and_empty_output_are_explicit() -> TestResult {
        let p = preview(
            &[b"a", b"b"],
            BatchRenameSpec {
                mode: BatchMode::Numbering,
                numbering: Numbering { start: i64::MAX, step: 1, ..Default::default() },
                ..Default::default()
            },
        )?;
        assert_eq!(p.rows[1].verdict, BatchVerdict::Error);
        assert!(!p.can_apply, "sequence overflow or empty output allowed");
        for pattern in ["", "{bad}", "{", "}", "/"] {
            let p = preview(
                &[b"a"],
                BatchRenameSpec { pattern: pattern.into(), ..Default::default() },
            )?;
            assert_eq!(p.rows[0].verdict, BatchVerdict::Error);
        }
        Ok(())
    }
    #[test]
    fn unicode_locale_and_fixed_transliteration() -> TestResult {
        for (input, case, locale, expected) in [
            ("istanbul", CaseTransform::Upper, "tr", "İSTANBUL"),
            ("I", CaseTransform::Lower, "tr", "ı"),
            ("отчёт за март", CaseTransform::Title, "ru", "Отчёт За Март"),
            ("ОТЧЁТ ЗА МАРТ", CaseTransform::Sentence, "ru", "Отчёт за март"),
        ] {
            let p = preview(
                &[input.as_bytes()],
                BatchRenameSpec {
                    mode: BatchMode::Case,
                    case,
                    locale: locale.into(),
                    ..Default::default()
                },
            )?;
            assert_eq!(new(&p.rows[0])?, expected.as_bytes());
        }
        let p = preview(
            &["ёжик".as_bytes(), "ежик".as_bytes(), "щука".as_bytes(), "ъь".as_bytes()],
            BatchRenameSpec { mode: BatchMode::Case, translit: true, ..Default::default() },
        )?;
        assert_eq!(new(&p.rows[0])?, b"ezhik");
        assert_eq!(new(&p.rows[1])?, b"ezhik_2");
        assert_eq!(new(&p.rows[2])?, b"shchuka");
        assert_eq!(p.rows[3].verdict, BatchVerdict::Error);
        assert!(!p.can_apply, "unsafe transliteration allowed");
        Ok(())
    }
    #[test]
    fn cycles_occupancy_suffix_and_exclusion_fixed_point() -> TestResult {
        let items = vec![item(b"a")?, item(b"b")?];
        let occupied =
            vec![(b"parent-key".to_vec(), b"a".to_vec()), (b"parent-key".to_vec(), b"b".to_vec())];
        let spec = BatchRenameSpec {
            mode: BatchMode::FindReplace,
            find: "a|b".into(),
            replacement: "${0}".into(),
            regex: true,
            ..Default::default()
        };
        let p = preview_batch_rename(&items, &spec, &occupied)?;
        assert_eq!(p.unchanged, 2);
        assert!(p.conflicts.is_empty(), "cycle within selection falsely conflicts");
        // Reverse numbering swaps selected names; occupied source names are released together.
        let p = preview_batch_rename(
            &[item(b"1")?, item(b"2")?],
            &BatchRenameSpec {
                mode: BatchMode::Numbering,
                numbering: Numbering { reverse: true, ..Default::default() },
                ..Default::default()
            },
            &[],
        )?;
        assert!(p.can_apply, "valid permutation blocked");
        assert_eq!(new(&p.rows[0])?, b"2");
        assert_eq!(new(&p.rows[1])?, b"1");
        let occupied = vec![(b"parent-key".to_vec(), b"3".to_vec())];
        let spec = BatchRenameSpec {
            mode: BatchMode::Numbering,
            numbering: Numbering { start: 2, ..Default::default() },
            conflict_strategy: ConflictStrategy::Exclude,
            ..Default::default()
        };
        let p = preview_batch_rename(&[item(b"1")?, item(b"2")?], &spec, &occupied)?;
        assert!(
            p.rows.iter().all(|r| r.verdict == BatchVerdict::Excluded),
            "excluded rows still affect rename plan"
        );
        assert!(!p.can_apply, "exclusion fixed point left plan applicable");
        let p = preview(
            &[b"a.txt", b"b.txt"],
            BatchRenameSpec {
                pattern: "x".into(),
                conflict_strategy: ConflictStrategy::Suffix,
                ..Default::default()
            },
        )?;
        assert_eq!(new(&p.rows[0])?, b"x.txt");
        assert_eq!(new(&p.rows[1])?, b"x (2).txt");
        assert!(p.can_apply, "resolved suffix plan blocked");
        let p =
            preview(&[b"a", b"b"], BatchRenameSpec { pattern: "x".into(), ..Default::default() })?;
        assert_eq!(p.conflicts, vec![0, 1]);
        assert!(!p.can_apply, "occupied name admitted without resolution");
        Ok(())
    }
}
