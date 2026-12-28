//! Typed projection of the inspector. Preserve exact integers across the Qt JS boundary.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub(crate) enum PropertyId {
    Count,
    Size,
    Types,
    Earliest,
    Latest,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub(crate) enum PropertyValue {
    Number(u128),
    Seconds(i64),
    Names(BTreeSet<String>),
}
enum Format {
    Decimal,
    Bytes,
    Timestamp,
    Mime,
}
#[derive(Default, Serialize, Deserialize, PartialEq, Debug)]
pub(crate) struct Summary(BTreeMap<PropertyId, PropertyValue>);
impl PropertyId {
    fn format(self) -> Format {
        match self {
            Self::Count => Format::Decimal,
            Self::Size => Format::Bytes,
            Self::Types => Format::Mime,
            Self::Earliest | Self::Latest => Format::Timestamp,
        }
    }
    fn display(self, value: &PropertyValue) -> Option<String> {
        match (self.format(), value) {
            (Format::Decimal | Format::Bytes, PropertyValue::Number(n)) => Some(n.to_string()),
            (Format::Timestamp, PropertyValue::Seconds(n)) => Some(n.to_string()),
            (Format::Mime, PropertyValue::Names(names)) => {
                Some(names.iter().cloned().collect::<Vec<_>>().join(", "))
            },
            _ => None,
        }
    }
    fn compare(self, a: &PropertyValue, b: &PropertyValue) -> Option<std::cmp::Ordering> {
        use PropertyValue::{Names, Number, Seconds};
        match (self.format(), a, b) {
            (Format::Decimal | Format::Bytes, Number(x), Number(y)) => Some(x.cmp(y)),
            (Format::Timestamp, Seconds(x), Seconds(y)) => Some(x.cmp(y)),
            (Format::Mime, Names(x), Names(y)) => Some(x.cmp(y)),
            _ => None,
        }
    }
}
impl Summary {
    pub(crate) fn add(&mut self, mime: &str, size: Option<u64>, seconds: Option<i64>) {
        use PropertyId::{Count, Earliest, Latest, Size, Types};
        use PropertyValue::{Names, Number, Seconds};
        for (id, delta) in [(Count, 1), (Size, u128::from(size.unwrap_or_default()))] {
            if let Number(n) = self.0.entry(id).or_insert(Number(0)) {
                *n = n.saturating_add(delta);
            }
        }
        if let Names(types) = self.0.entry(Types).or_insert_with(|| Names(BTreeSet::new())) {
            if !types.contains(mime) {
                types.insert(mime.to_owned());
            }
        }
        if let Some(sec) = seconds {
            for (id, order) in
                [(Earliest, std::cmp::Ordering::Less), (Latest, std::cmp::Ordering::Greater)]
            {
                let candidate = Seconds(sec);
                let previous = self.0.entry(id).or_insert(Seconds(sec));
                if id.compare(&candidate, previous) == Some(order) {
                    *previous = candidate;
                }
            }
        }
    }
    pub(crate) fn json(&self) -> String {
        let fields: BTreeMap<_, _> =
            self.0.iter().filter_map(|(id, v)| Some((id, id.display(v)?))).collect();
        serde_json::to_string(&fields).unwrap_or_default()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serialized_summary_preserves_counts_and_large_sizes()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut summary = Summary::default();
        for i in 0..12 {
            summary.add(&format!("image/{}", i % 3), Some(u64::MAX), Some(9 - i));
        }
        let bytes = serde_json::to_vec(&summary)?;
        assert_eq!(serde_json::from_slice::<Summary>(&bytes)?, summary);
        let fields: serde_json::Value = serde_json::from_str(&summary.json())?;
        assert_eq!(fields["Count"], "12");
        assert_eq!(fields["Size"], (12 * u128::from(u64::MAX)).to_string());
        assert_eq!(fields["Types"], "image/0, image/1, image/2");
        assert_eq!(fields["Earliest"], "-2");
        assert_eq!(fields["Latest"], "9");
        assert_eq!(PropertyId::Size.display(&PropertyValue::Seconds(2)), None);
        Ok(())
    }
}
