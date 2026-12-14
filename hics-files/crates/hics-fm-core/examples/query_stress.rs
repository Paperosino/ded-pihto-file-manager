//! Deterministic parser stress corpus. No external fuzzer or filesystem required.
use hics_fm_core::{MatchMode, ParseErrorCode, parse_query};

fn main() {
    for depth in 1..=128 {
        let input = format!("{}file{}", "(".repeat(depth), ")".repeat(depth));
        let result = parse_query(&input, MatchMode::Plain);
        if depth <= 32 {
            assert!(result.is_ok(), "depth {depth}: {result:?}");
        } else {
            assert_eq!(result.err().map(|e| e.code), Some(ParseErrorCode::TooDeep));
        }
    }
    let atoms = [
        "(",
        ")",
        "name:",
        "size:",
        "-",
        "|",
        "OR",
        " ",
        "\\",
        "\"",
        "тест",
        "👩‍💻",
        ":",
        "0",
        "..",
        ">",
        "date:",
        "\0",
        "é",
        "*",
        "?",
        "tag:",
    ];
    let mut seed = 13_u32;
    for i in 0..1_000_000 {
        let mut input = String::new();
        for _ in 0..(i % 31) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            input.push_str(atoms[(seed >> 8) as usize % atoms.len()]);
        }
        input.push_str(&i.to_string());
        let mode = [MatchMode::Plain, MatchMode::Glob, MatchMode::Fuzzy, MatchMode::Regex][i % 4];
        if let Err(e) = parse_query(&input, mode) {
            assert!(input.get(e.span.clone()).is_some(), "{i} {input:?} {e:?}");
        }
    }
    println!("PASS: 1000000 unique query inputs and depth boundary 32/33");
}
