//! P-01…P-12, docs/spec/22-testing-qa.md §4.2.
use hics_fm_core::{
    DirFilter, EntryClass, EntryId, EntryName, FilterEntry, MatchMode, NavigationHistory,
    Selection, SizeFormat, SizeUnit, Uri, natural_compare,
};
use proptest::{collection::vec, prelude::*};
use std::collections::BTreeSet;

fn components() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![1 => Just(vec![255]), 1 => Just(b"00000000001".to_vec()), 1 => Just(b"0".to_vec()),
    6 => vec(1u8..=255,1..256).prop_map(|mut v| {
        for b in &mut v {if *b == b'/' {*b=b'%';}}
        if v==b"." || v==b".." {v[0]=b'#';}
        v
    })]
}
fn local() -> impl Strategy<Value = Uri> {
    vec(components(), 0..6).prop_map(|parts| {
        let mut path = vec![b'/'];
        path.extend(parts.join(&b'/'));
        Uri::from_absolute_bytes(&path).expect("absolute path with valid components")
    })
}
fn sorted(mut v: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    v.sort_unstable_by(|a, b| natural_compare(a, b));
    v
}
fn amount(fmt: SizeFormat, n: u64, base: u128) -> u128 {
    let labels = ["0", "1", "2", "3", "4", "5"];
    let text = fmt.format_with_units(n, labels);
    let (value, unit) = text.split_once('\u{a0}').expect("value and unit");
    let normalized = value.replace(',', ".");
    let (whole, frac) = normalized.split_once('.').unwrap_or((&normalized, ""));
    let hundredths = whole.parse::<u128>().expect("integer part") * 100
        + format!("{frac:0<2}").parse::<u128>().expect("fraction");
    hundredths * base.pow(unit.parse().expect("unit index"))
}
fn selected(a: u64, b: u64) -> BTreeSet<EntryId> {
    let order = (0..128).map(EntryId).collect::<Vec<_>>();
    let mut s = Selection::default();
    s.replace(EntryId(a));
    s.select_range(EntryId(b), &order);
    s.ids().collect()
}
fn visible(pattern: &str, entries: &[FilterEntry<'_>]) -> BTreeSet<u32> {
    let mut f = DirFilter::new();
    f.set_mode(MatchMode::Regex);
    f.set_needle(pattern);
    f.apply(entries).expect("valid literal alternation").iter().copied().collect()
}
proptest! {
    #![proptest_config(ProptestConfig{
        cases: std::env::var("HICS_PROPTEST_CASES").map_or(2048,|v| v.parse::<u32>().ok().filter(|n|*n>0).expect("positive cases")),
        ..ProptestConfig::default()
    })]
    #[test]
    fn p_01(u in local()) {
        prop_assert_eq!(Uri::parse(u.as_str()), Ok(u));
    }
    #[test]
    fn p_02(u in local()) {
        let parsed = Uri::parse(u.as_str()).expect("rendered URI");
        prop_assert_eq!(parsed.as_str(), u.as_str());
    }
    #[test]
    fn p_03(parts in vec(prop_oneof![Just("."),Just(".."),Just(""),Just("%2e"),Just("x"),Just("%25")],0..32)) {
        let text = format!("file:///{}", parts.join("/"));
        if let Ok(u) = Uri::canonicalize(&text) {
            prop_assert_eq!(Uri::canonicalize(u.as_str()), Ok(u));
        }
    }
    #[test]
    fn p_04(bytes in vec(any::<u8>(),0..4096)) {
        let _parsed = Uri::parse(&String::from_utf8_lossy(&bytes));
        let _raw = Uri::from_absolute_bytes(&bytes);
    }
    #[test]
    fn p_05(b in components()) {
        let name = EntryName::new(b.clone()).expect("valid POSIX leaf");
        prop_assert_eq!(name.as_bytes(), b);
    }
    #[test]
    fn p_06(pairs in vec((any::<u64>(),components()),0..64)) {
        let original = sorted(pairs.iter().map(|(_, b)| b.clone()).collect());
        let mut shuffled = pairs;
        shuffled.sort_by_key(|(key, _)| *key);
        prop_assert_eq!(sorted(shuffled.into_iter().map(|(_, b)| b).collect()), original);
    }
    #[test]
    fn p_07(v in vec(components(),0..64)) {
        let once = sorted(v);
        prop_assert_eq!(sorted(once.clone()), once);
    }
    #[test]
    fn p_08(a in components(),b in components(),c in components()) {
        let ab = natural_compare(&a, &b);
        prop_assert_eq!(ab, natural_compare(&b, &a).reverse());
        prop_assert_eq!(ab.is_eq(), a == b);
        if ab.is_le() && natural_compare(&b, &c).is_le() {
            prop_assert!(natural_compare(&a, &c).is_le());
        }
    }
    #[test]
    fn p_09(x in 0u64..1<<50,y in 0u64..1<<50, decimal_comma in any::<bool>()) {
        for (unit, base) in [(SizeUnit::Iec, 1024), (SizeUnit::Si, 1000), (SizeUnit::Bytes, 1)] {
            let fmt = SizeFormat { unit, decimal_comma };
            for (a, b) in [(x.min(y), x.max(y)), (x, x + 1)] {
                let lo = amount(fmt, a, base);
                let hi = amount(fmt, b, base);
                prop_assert!(lo <= hi, "{:?} {} -> {}, {} -> {}", unit, a, lo, b, hi);
            }
        }
    }
    #[test]
    fn p_10(k in 0usize..NavigationHistory::LIMIT) {
        let mut h = NavigationHistory::default();
        for n in 0..=k {
            h.visit(Uri::parse(&format!("file:///{n}")).expect("numbered location"));
        }
        for _ in 0..k {
            prop_assert!(h.back().is_some());
        }
        for n in 1..=k {
            prop_assert_eq!(h.forward(), Uri::parse(&format!("file:///{n}")).ok());
        }
        prop_assert_eq!(h.forward(), None);
    }
    #[test]
    fn p_11(a in 0u64..128,b in 0u64..128) {
        let expected = (a.min(b)..=a.max(b)).map(EntryId).collect::<BTreeSet<_>>();
        prop_assert_eq!(selected(a, b), expected.clone());
        prop_assert_eq!(selected(b, a), expected);
    }
    #[test]
    fn p_12(a in "[abc]{1,3}", b in "[abc]{1,3}", names in vec("[a-cA-C]{1,12}",0..32)) {
        let entries = names
            .iter()
            .zip(1..)
            .map(|(name, id)| FilterEntry {
                id: EntryId(id),
                name,
                size: None,
                modified: None,
                kind: EntryClass::File,
                path: None,
            })
            .collect::<Vec<_>>();
        let mut expected = visible(&a, &entries);
        expected.extend(visible(&b, &entries));
        prop_assert_eq!(visible(&format!("{a}|{b}"), &entries), expected);
    }
}

#[test]
fn unit_transitions_preserve_order() {
    for (unit, base) in [(SizeUnit::Iec, 1024u64), (SizeUnit::Si, 1000)] {
        for decimal_comma in [true, false] {
            let fmt = SizeFormat { unit, decimal_comma };
            for power in 1..=5 {
                let edge = base.pow(power);
                let values = [edge - 1, edge, edge + 1].map(|n| amount(fmt, n, base.into()));
                assert!(
                    values.is_sorted(),
                    "P-09 {fmt:?} boundary {edge}: {values:?} must be ascending"
                );
            }
        }
    }
}

#[test]
fn local_uri_roundtrips_delimiters_and_binary_names() {
    for input in [b"/".as_slice(), b"/?#%", b"/\xff", b"/a/../b", b"/./a//b"] {
        let u = Uri::from_absolute_bytes(input).expect("absolute local path");
        assert_eq!(Uri::parse(u.as_str()), Ok(u), "P-01 {input:?}");
    }
    for input in ["file:///a?b", "file:///a#b", "file:///%00", "file:///bad%"] {
        assert!(Uri::parse(input).is_err(), "P-04 must reject {input}");
    }
    for input in [b"".as_slice(), b".", b"..", b"/", b"\0"] {
        assert!(EntryName::new(input.to_vec()).is_err(), "P-05 must reject {input:?}");
    }
}

// Synthetic replay contract for the literal %2F filename from the F-07 corpus.
#[test]
fn regression_9cdd19f8a04e() {
    let input = include_bytes!(
        "../../../fuzz/regressions/uri/9cdd19f8a04e5ad3bcf89805fded768b83331eb5c8d261901a3a230c3e2b6c47"
    );
    let text = std::str::from_utf8(input).expect("ASCII URI fixture");
    let parsed = Uri::parse(text).expect("valid literal percent escape");
    assert_eq!(parsed.local_bytes(), b"/example/%2F", "single decode for {text}");
    assert_eq!(parsed.as_str(), text, "round trip for {text}");
}
