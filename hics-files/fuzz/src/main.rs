//! Deterministic F-07 checks on single-component POSIX names, without opening paths.
use hics_fm_core::{EntryName, Uri};
use std::io::{self, BufRead, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let parent = Uri::from_absolute_bytes(b"/example")?;
    let mut cases = 0;
    for row in io::stdin().lock().lines() {
        let row = row?;
        if row.is_empty() || row.len() > 506 || row.len() % 2 != 0 || !row.is_ascii() {
            return Err("invalid hex seed length".into());
        }
        let seed = (0..row.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&row[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()?;
        for byte in (1..=255).filter(|b| *b != b'/') {
            for name in [
                seed.clone(),
                [vec![byte], seed.clone()].concat(),
                [seed.clone(), vec![byte]].concat(),
            ] {
                if name == seed && byte != 1 {
                    continue;
                }
                let child = parent.join(&name)?;
                let expected = [b"/example/".to_vec(), name.clone()].concat();
                assert_eq!(
                    Uri::parse(child.as_str())?.local_bytes(),
                    expected,
                    "URI round trip for {name:?}"
                );
                let entry = EntryName::new(name)?;
                assert_eq!(
                    EntryName::from_escaped_text(&entry.edit_text())?,
                    entry,
                    "byte editor round trip for {entry:?}"
                );
                cases += 1;
            }
        }
    }
    if cases == 0 {
        return Err("no URI cases".into());
    }
    writeln!(io::stdout().lock(), "PASS F-07 {cases} names")?;
    Ok(())
}
