//! REQ-ENG-016: inspect direct file items before cfg expansion.
use std::{env, fs, process::ExitCode};
use syn::{Item, spanned::Spanned};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Use,
    Value,
    Type,
    Impl,
    Function,
    Tests,
}

fn group(item: &Item) -> Option<Group> {
    match item {
        Item::Use(_) => Some(Group::Use),
        Item::Const(_) | Item::Static(_) => Some(Group::Value),
        Item::Struct(_)
        | Item::Enum(_)
        | Item::Union(_)
        | Item::Type(_)
        | Item::Trait(_)
        | Item::TraitAlias(_) => Some(Group::Type),
        Item::Impl(_) => Some(Group::Impl),
        Item::Fn(_) => Some(Group::Function),
        Item::Mod(m)
            if m.ident == "tests"
                && m.attrs.iter().any(|a| {
                    a.path().is_ident("cfg")
                        && a.parse_args::<syn::Path>().is_ok_and(|p| p.is_ident("test"))
                }) =>
        {
            Some(Group::Tests)
        },
        _ => None,
    }
}

fn inspect(file: &syn::File, mut report: impl FnMut(Group, usize, Group, usize)) -> usize {
    let mut previous = None;
    let mut classified = 0;
    for item in &file.items {
        let Some(current) = group(item) else {
            continue;
        };
        classified += 1;
        let line = item.span().start().line;
        if let Some((before, start)) = previous {
            if current < before {
                report(before, start, current, line);
            }
        }
        previous = Some((current, line));
    }
    classified
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let strict = match args.next().as_deref() {
        Some("strict") => true,
        Some("report") => false,
        _ => return ExitCode::from(2),
    };
    let (mut files, mut items, mut skipped, mut affected, mut findings) = (0, 0, 0, 0, 0);
    for path in args {
        let file = match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| {
            syn::parse_file(&s).map_err(|e| format!("{}: {e}", e.span().start().line))
        }) {
            Ok(file) => file,
            Err(error) => {
                eprintln!("{path}: {error}");
                return ExitCode::from(2);
            },
        };
        let initial = findings;
        let count = inspect(&file, |before, start, current, line| {
            println!("{path}:{line}: {current:?} after {before:?} at {start}");
            findings += 1;
        });
        files += 1;
        items += count;
        skipped += file.items.len() - count;
        if findings > initial {
            affected += 1;
        }
    }
    if files == 0 {
        eprintln!("no input files");
        return ExitCode::from(2);
    }
    println!(
        "files={files} classified={items} skipped={skipped} affected={affected} inversions={findings}"
    );
    ExitCode::from(u8::from(strict && findings > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_nested_items_and_macro_tokens() -> syn::Result<()> {
        let file = syn::parse_file(
            "//! docs
             pub use crate::X;
             static S: usize = 0;
             const C: usize = 1;
             struct X;
             impl X { fn f() {} const A: usize = 1; }
             mod inner { fn f() {} struct Y; }
             emit! { fn g() {} use foo; }
             const fn f() {}
             #[cfg(test)] mod tests {}",
        )?;
        assert_eq!(inspect(&file, |_, _, _, _| panic!("unexpected inversion")), 7);
        Ok(())
    }

    #[test]
    fn reports_adjacent_descents_across_unclassified_items() -> syn::Result<()> {
        let file = syn::parse_file(
            "#[cfg(test)] mod tests;
             fn f() {}
             mod other;
             pub(crate) struct X;
             use foo;",
        )?;
        let mut rows = Vec::new();
        assert_eq!(inspect(&file, |a, b, c, d| rows.push((a, b, c, d))), 4);
        assert_eq!(
            rows,
            [
                (Group::Tests, 1, Group::Function, 2),
                (Group::Function, 2, Group::Type, 4),
                (Group::Type, 4, Group::Use, 5),
            ]
        );
        Ok(())
    }
}
