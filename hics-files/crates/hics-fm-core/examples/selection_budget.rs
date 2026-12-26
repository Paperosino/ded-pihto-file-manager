//! Exercise receipt ownership with a full projected order and retained selection.
use hics_fm_core::SelectionContext;
use std::time::Instant;

fn main() -> Result<(), &'static str> {
    let order: Vec<_> = (0..100_000u64).map(|i| (format!("file:///dir/{i}"), i)).collect();
    let mut selection = SelectionContext::default();
    let start = Instant::now();
    selection.select_all(&order);
    selection.select(order.last().ok_or("empty")?, 2, &order);
    selection.apply_matches(&order, Some(true));
    if !selection.begin_preview(true) {
        return Err("preview");
    }
    selection.select_all(&order);
    let captured = selection.begin_rename();
    let from = hics_fm_core::Uri::parse("file:///dir").map_err(|_| "from")?;
    let to = hics_fm_core::Uri::parse("file:///next").map_err(|_| "to")?;
    selection.finish_rename(&captured, &from, &to, true);
    selection.finish_preview(true);
    let elapsed = start.elapsed();
    if selection.len() != order.len()
        || !order.iter().all(|(uri, id)| selection.contains(&uri.replace("/dir/", "/next/"), id))
    {
        return Err("lost receipts");
    }
    println!("selection/range_100k ns={}", elapsed.as_nanos());
    Ok(())
}
