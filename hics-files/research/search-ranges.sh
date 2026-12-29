#!/usr/bin/env bash
# Run from hics-files with TMPDIR on disk. Only the offset mapping is under test.
set -euo pipefail
d=$(mktemp -d "${TMPDIR:?}/search-ranges.XXXXXXXX")
trap 'rm -rf "$d"' EXIT
source_file=crates/hics-fm-search/src/presentation.rs
extract() {
    sed -n '/^fn ranges(/,/^}/p' | sed "s/^fn ranges(/fn $1(/"
}
{
    cat <<'RS'
type Result<T> = std::result::Result<T, &'static str>;
fn folded(s: &str) -> Result<String> {
    assert!(s.is_ascii());
    Ok(s.to_ascii_lowercase())
}
RS
    git show "996a3702:./$source_file" | extract before
    extract after < "$source_file"
    cat <<'RS'
fn main() {
    let mut n = 0;
    for b in 0..=127u8 {
        let c = char::from(b);
        for s in [format!("{c}aA{c}"), format!("abc-{c}{c}-A"), format!("{c}")] {
            for needle in ["", "aa", "a", "é", "-", &c.to_string(), &format!("{c}{c}")] {
                assert_eq!(before(&s, needle), after(&s, needle));
                n += 1;
            }
        }
    }
    println!("compared {n}");
    for _ in 0..3 {
        for f in [before, after] {
            let t = std::time::Instant::now();
            for i in 0..10000 {
                std::hint::black_box(f(&format!("hit-{i}"), "hit-").unwrap());
            }
            println!("{:?}", t.elapsed());
        }
    }
}
RS
} > "$d/ranges.rs"
rustc --edition 2024 "$d/ranges.rs" -o "$d/ranges"
"$d/ranges"
