//! Immutable indices into a completed report; only one bounded page is serialized on demand.
use hics_fm_core::{EntryName, Uri};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};
use tokio_util::sync::CancellationToken;
const PAGE_SIZE: usize = 25;
#[derive(Clone, Copy)]
enum Row {
    Result(usize),
    Unprocessed(usize),
}
struct QueryCache {
    unprocessed: String,
    needle: String,
    problems: bool,
    rows: Vec<Row>,
}
pub(crate) struct ReportPages {
    archive: Arc<Value>,
    all: Vec<Row>,
    problems: Vec<Row>,
    cache: Mutex<Option<QueryCache>>,
}
impl ReportPages {
    pub(crate) fn new(archive: Arc<Value>) -> Self {
        let mut pages = Self::empty(archive);
        pages.populate(&|| false);
        pages
    }
    fn empty(archive: Arc<Value>) -> Self {
        Self { archive, all: Vec::new(), problems: Vec::new(), cache: Mutex::default() }
    }
    pub(crate) fn new_until(archive: Arc<Value>, cancelled: &dyn Fn() -> bool) -> Option<Self> {
        let mut pages = Self::empty(archive);
        pages.populate(cancelled).then_some(pages)
    }
    fn populate(&mut self, cancelled: &dyn Fn() -> bool) -> bool {
        let mut processed = HashSet::new();
        if let Some(results) = self.archive.get("results").and_then(|v| v.as_array()) {
            for (index, result) in results.iter().enumerate() {
                if cancelled() {
                    return false;
                }
                self.all.push(Row::Result(index));
                if result.get("status").and_then(Value::as_str) != Some("ok") {
                    self.problems.push(Row::Result(index));
                }
                if let Some(uri) = result.get("uri").and_then(|v| v.as_str()) {
                    processed.insert(uri);
                }
            }
        }
        if let Some(requested) = self.archive.get("requestedSources").and_then(|v| v.as_array()) {
            for (index, uri) in requested.iter().enumerate() {
                if cancelled() {
                    return false;
                }
                if uri.as_str().is_some_and(|uri| !processed.contains(uri)) {
                    self.all.push(Row::Unprocessed(index));
                    self.problems.push(Row::Unprocessed(index));
                }
            }
        }
        !cancelled()
    }
    #[cfg(test)]
    fn page(&self, page: i32, only_problems: bool) -> Result<String, String> {
        self.search(page, only_problems, "", &CancellationToken::new())
    }
    pub(crate) fn search(
        &self,
        page: i32,
        only_problems: bool,
        query: &str,
        cancellation: &CancellationToken,
    ) -> Result<String, String> {
        if cancellation.is_cancelled() {
            return Err(crate::model::message("report_cancelled", &[]).to_string());
        }
        let unprocessed = crate::model::message("report_unprocessed", &[]).to_string();
        let candidates = if only_problems { &self.problems } else { &self.all };
        if query.is_empty() {
            return self.render(page, only_problems, query, candidates, &unprocessed, cancellation);
        }
        let needle = crate::search_text::prepare(query)
            .map_err(|error| {
                crate::model::message("report_query", &[&error.to_string()]).to_string()
            })?
            .folded;
        let cached = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .filter(|cache| {
                cache.unprocessed == unprocessed
                    && cache.problems == only_problems
                    && cache.needle == needle
            })
            .map(|cache| cache.rows.clone());
        if let Some(rows) = cached {
            if cancellation.is_cancelled() {
                return Err(crate::model::message("report_cancelled", &[]).to_string());
            }
            return self.render(page, only_problems, query, &rows, &unprocessed, cancellation);
        }
        let mut matches = Vec::new();
        for &row in candidates {
            if cancellation.is_cancelled() {
                return Err(crate::model::message("report_cancelled", &[]).to_string());
            }
            if self.matches(row, &unprocessed, &needle, cancellation)? {
                matches.push(row);
            }
        }
        if cancellation.is_cancelled() {
            return Err(crate::model::message("report_cancelled", &[]).to_string());
        }
        *self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(QueryCache {
            unprocessed: unprocessed.clone(),
            needle,
            problems: only_problems,
            rows: matches.clone(),
        });
        self.render(page, only_problems, query, &matches, &unprocessed, cancellation)
    }
    fn matches(
        &self,
        row: Row,
        unprocessed: &str,
        needle: &str,
        cancellation: &CancellationToken,
    ) -> Result<bool, String> {
        let contains = |text: &str| -> Result<bool, String> {
            if cancellation.is_cancelled() {
                return Err(crate::model::message("report_cancelled", &[]).to_string());
            }
            let prepared = crate::search_text::prepare_report_field(text).map_err(|error| {
                crate::model::message("report_field", &[&error.to_string()]).to_string()
            })?;
            if cancellation.is_cancelled() {
                return Err(crate::model::message("report_cancelled", &[]).to_string());
            }
            Ok(prepared.folded.contains(needle))
        };
        let uri_matches = |text: &str| -> Result<bool, String> {
            if contains(text)? {
                return Ok(true);
            }
            if let Ok(uri) = Uri::parse(text) {
                if let Ok(path) = std::str::from_utf8(uri.local_bytes()) {
                    return contains(path);
                }
            }
            Ok(false)
        };
        match row {
            Row::Result(index) => {
                let row =
                    self.archive.get("results").and_then(|v| v.get(index)).ok_or_else(|| {
                        crate::model::message("report_unavailable", &[]).to_string()
                    })?;
                for key in ["name", "operationId"] {
                    if let Some(text) = row.get(key).and_then(Value::as_str) {
                        if contains(text)? {
                            return Ok(true);
                        }
                    }
                }
                for key in ["uri", "targetUri"] {
                    if let Some(text) = row.get(key).and_then(Value::as_str) {
                        if uri_matches(text)? {
                            return Ok(true);
                        }
                    }
                }
                for (key, text) in [
                    ("selinuxDenied", "SELinux"),
                    ("capabilitiesDenied", "capabilities"),
                    ("xattrsUnsupported", "xattr"),
                    ("ownerDenied", "ownership"),
                    ("nfsServerDenied", "nfs-server-restriction"),
                    ("specialBitsCleared", "special mode"),
                ] {
                    if row.get("metadataWarnings").and_then(|v| v.get(key)).and_then(Value::as_bool)
                        == Some(true)
                        && contains(text)?
                    {
                        return Ok(true);
                    }
                }
                if let Some(steps) = row.get("completedSteps").and_then(|v| v.as_array()) {
                    for step in steps {
                        if let Some(text) = step.get("targetUri").and_then(|v| v.as_str()) {
                            if uri_matches(text)? {
                                return Ok(true);
                            }
                        }
                        if let Some(text) = step.get("operationId").and_then(|v| v.as_str()) {
                            if contains(text)? {
                                return Ok(true);
                            }
                        }
                    }
                }
                if let Some(text) = row.get("detail").and_then(|v| v.as_str()) {
                    return contains(text);
                }
                Ok(false)
            },
            Row::Unprocessed(index) => {
                let uri = self
                    .archive
                    .get("requestedSources")
                    .and_then(|v| v.get(index))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                Ok(uri_matches(uri)? || contains(&unprocessed_name(uri))? || contains(unprocessed)?)
            },
        }
    }
    fn render(
        &self,
        page: i32,
        only_problems: bool,
        query: &str,
        indices: &[Row],
        unprocessed: &str,
        cancellation: &CancellationToken,
    ) -> Result<String, String> {
        let page = usize::try_from(page)
            .map_err(|_| crate::model::message("report_number", &[]).to_string())?;
        let pages = indices.len().div_ceil(PAGE_SIZE).max(1);
        if page >= pages {
            return Err(crate::model::message("report_unavailable", &[]).to_string());
        }
        let mut rows = Vec::with_capacity(PAGE_SIZE);
        for row in indices.iter().skip(page * PAGE_SIZE).take(PAGE_SIZE) {
            if cancellation.is_cancelled() {
                return Err(crate::model::message("report_cancelled", &[]).to_string());
            }
            rows.push(match row {
                Row::Result(index) => {
                    let original = self
                        .archive
                        .get("results")
                        .and_then(|v| v.get(*index))
                        .unwrap_or(&Value::Null);
                    let mut row = original
                        .as_object()
                        .map(|o| {
                            o.iter()
                                .filter(|(k, _)| k.as_str() != "completedSteps")
                                .map(|(k, v)| (k.clone(), v.clone()))
                                .collect::<serde_json::Map<String, Value>>()
                        })
                        .unwrap_or_default();
                    if let Some(steps) = original.get("completedSteps").and_then(|v| v.as_array()) {
                        row.insert("completedStepCount".into(), json!(steps.len()));
                        row.insert(
                            "completedSteps".into(),
                            json!(steps.iter().take(25).cloned().collect::<Vec<_>>()),
                        );
                    }
                    Value::Object(row)
                },
                Row::Unprocessed(index) => {
                    let uri = self
                        .archive
                        .get("requestedSources")
                        .and_then(|v| v.get(*index))
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let name = unprocessed_name(uri);
                    json!({"uri":uri,"name":name,"status":"unprocessed","detail":unprocessed})
                },
            });
        }
        if cancellation.is_cancelled() {
            return Err(crate::model::message("report_cancelled", &[]).to_string());
        }
        Ok(json!({"page":page,"pages":pages,"count":indices.len(),"problems":only_problems,"query":query,"rows":rows}).to_string())
    }
}
fn unprocessed_name(uri: &str) -> String {
    Uri::parse(uri)
        .ok()
        .and_then(|uri| {
            EntryName::new(
                uri.local_bytes().rsplit(|&b| b == b'/').next().unwrap_or_default().to_vec(),
            )
            .ok()
        })
        .map(|name| name.display_one_line().into_owned())
        .unwrap_or_else(|| uri.to_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_report_index_discards_processed_and_unprocessed_rows() {
        let archive = Arc::new(json!({
            "results": [{"uri": "file:///a", "status": "ok"}],
            "requestedSources": ["file:///a", "file:///b"]
        }));
        for stop in 1..=4 {
            let count = std::cell::Cell::new(0);
            let pages = ReportPages::new_until(archive.clone(), &|| {
                count.set(count.get() + 1);
                count.get() == stop
            });
            assert!(pages.is_none(), "partial index at {stop}");
            assert_eq!(count.get(), stop);
        }
        assert_eq!(ReportPages::new_until(archive, &|| false).map(|p| p.all.len()), Some(2));
    }

    #[test]
    fn cancelled_report_page_never_returns_plain_or_cached_rows() -> Result<(), String> {
        let pages = ReportPages::new(Arc::new(json!({"results":[{"name":"file","status":"ok"}]})));
        let token = CancellationToken::new();
        let plain = pages.search(0, false, "", &token)?;
        let cached = pages.search(0, false, "file", &token)?;
        token.cancel();
        for query in ["", "file"] {
            let result = pages.search(0, false, query, &token);
            assert!(result.is_err(), "cancelled page returned for {query:?}");
        }
        let retry = CancellationToken::new();
        assert_eq!(pages.search(0, false, "", &retry)?, plain);
        assert_eq!(pages.search(0, false, "file", &retry)?, cached);
        Ok(())
    }

    #[test]
    fn later_pages_filters_unprocessed_and_raw_details_remain_exact()
    -> Result<(), Box<dyn std::error::Error>> {
        let detail = "длинная причина\n".repeat(100);
        let results: Vec<_> = (0..250).map(|index| json!({"uri":format!("file:///source/{index}"),"name":format!("name-{index}"),"status":if index % 50 == 0 {"error"} else {"ok"},"detail":detail})).collect();
        let mut requested: Vec<_> =
            (0..250).map(|index| json!(format!("file:///source/{index}"))).collect();
        requested.push(json!("file:///source/raw-%FF%0A"));
        let pages =
            ReportPages::new(Arc::new(json!({"results":results,"requestedSources":requested})));
        let late: Value = serde_json::from_str(&pages.page(9, false)?)?;
        assert_eq!(late["count"], 251);
        assert_eq!(late["pages"], 11);
        assert_eq!(late.get("rows").and_then(|v| v.as_array()).ok_or("rows")?.len(), 25);
        assert_eq!(late["rows"][0]["uri"], "file:///source/225");
        assert_eq!(late["rows"][0]["detail"], detail);
        let last: Value = serde_json::from_str(&pages.page(10, false)?)?;
        assert_eq!(last.get("rows").and_then(|v| v.as_array()).ok_or("rows")?.len(), 1);
        assert_eq!(last["rows"][0]["uri"], "file:///source/raw-%FF%0A");
        assert_eq!(last["rows"][0]["status"], "unprocessed");
        let text = crate::model::message("report_unprocessed", &[]).to_string();
        assert_eq!(last["rows"][0]["detail"], text, "unprocessed row must use the active language");
        for _ in 0..2 {
            let found: Value =
                serde_json::from_str(&pages.search(0, true, &text, &CancellationToken::new())?)?;
            assert_eq!(
                found["count"], 1,
                "search for {text:?} must return exactly the pending row"
            );
            assert_eq!(
                found["rows"][0], last["rows"][0],
                "search and display must agree for {text:?}"
            );
        }
        let filtered: Value = serde_json::from_str(&pages.page(0, true)?)?;
        assert_eq!(filtered["count"], 6);
        assert_eq!(filtered["pages"], 1);
        assert_eq!(filtered["rows"][4]["uri"], "file:///source/200");
        assert!(pages.page(-1, false).is_err(), "negative report page accepted");
        assert!(pages.page(11, false).is_err(), "report accepted page 11 beyond end");
        Ok(())
    }
    #[test]
    fn unicode_substring_search_covers_fields_decoded_uris_and_compound_filters()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = Uri::from_absolute_bytes("/Документы/Отчёт.txt".as_bytes())?.to_string();
        let target = Uri::from_absolute_bytes("/Финал/итог.txt".as_bytes())?.to_string();
        let pages = ReportPages::new(Arc::new(json!({"results":[
            {"name":"Straße.txt","detail":"cafe\u{301} отказ","uri":source,"targetUri":target,"operationId":"ABC123","status":"ok"},
            {"name":"raw-\\xFF","uri":"file:///raw-%FF","status":"warning","metadataWarnings":{"selinuxDenied":true}},
            {"name":"other","status":"ok","metadataWarnings":{"selinuxDenied":false}}
        ],"requestedSources":[source,"file:///raw-%FF","file:///not-yet"]})));
        let cancel = CancellationToken::new();
        for query in ["STRASSE", "CAFÉ", "документы", "ФИНАЛ", "abc123"] {
            let page: Value = serde_json::from_str(&pages.search(0, false, query, &cancel)?)?;
            assert_eq!(page["count"], 1, "{query}");
            assert_eq!(page["query"], query);
        }
        for query in ["%ff", "\\xff", "selinux"] {
            let page: Value = serde_json::from_str(&pages.search(0, true, query, &cancel)?)?;
            assert_eq!(page["count"], 1, "{query}");
        }
        let excluded: Value = serde_json::from_str(&pages.search(0, true, "strasse", &cancel)?)?;
        assert_eq!(excluded["count"], 0);
        let unprocessed: Value = serde_json::from_str(&pages.search(0, true, "not-yet", &cancel)?)?;
        assert_eq!(unprocessed["rows"][0]["status"], "unprocessed");
        assert_eq!(
            serde_json::from_str::<Value>(&pages.search(0, false, "missing", &cancel)?)?["rows"],
            json!([])
        );
        cancel.cancel();
        assert!(pages.search(0, false, "x", &cancel).is_err(), "cancelled query x produced a page");
        Ok(())
    }
    #[test]
    fn search_covers_late_records_without_joining_fields_or_truncating_on_limits()
    -> Result<(), Box<dyn std::error::Error>> {
        let results: Vec<_> = (0..300).map(|i| json!({"uri":format!("file:///source/{i}"),"name":"alpha","detail":"beta","status":"ok"})).collect();
        let pages = ReportPages::new(Arc::new(json!({"results":results,"requestedSources":[]})));
        let cancellation = CancellationToken::new();
        let found: Value =
            serde_json::from_str(&pages.search(0, false, "source/299", &cancellation)?)?;
        assert_eq!(found["count"], 1);
        assert_eq!(found["rows"][0]["uri"], "file:///source/299");
        assert_eq!(
            serde_json::from_str::<Value>(&pages.search(0, false, "alphabeta", &cancellation)?)?["count"],
            0
        );
        assert!(
            pages.search(0, false, &"x".repeat(16 * 1024 + 1), &cancellation).is_err(),
            "query beyond 16 KiB accepted"
        );
        let large = ReportPages::new(Arc::new(
            json!({"results":[{"uri":"file:///short","detail":"x".repeat(16*1024+1),"status":"error"}],"requestedSources":[]}),
        ));
        assert_eq!(
            serde_json::from_str::<Value>(&large.search(0, true, "missing", &cancellation)?)?["count"],
            0
        );
        assert_eq!(
            serde_json::from_str::<Value>(&large.search(0, true, "short", &cancellation)?)?["count"],
            1
        );
        Ok(())
    }
    #[test]
    fn long_report_fields_preserve_unicode_and_matches_beyond_short_key_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        let detail = format!(
            "{} Straße cafe\u{301} {} конец",
            "padding ".repeat(8192),
            "tail ".repeat(8192)
        );
        let pages = ReportPages::new(Arc::new(json!({"results":[
            {"uri":"file:///source/long","name":"long","detail":detail,"status":"error"}
        ],"requestedSources":[]})));
        let cancel = CancellationToken::new();
        for query in ["STRASSE CAFÉ", "КОНЕЦ", "padding padding"] {
            let result: Value = serde_json::from_str(&pages.search(0, true, query, &cancel)?)?;
            assert_eq!(result["count"], 1, "{query}");
            assert_eq!(result["rows"][0]["detail"], detail);
        }
        assert_eq!(
            serde_json::from_str::<Value>(&pages.search(0, true, "absent", &cancel)?)?["count"],
            0
        );
        cancel.cancel();
        assert!(
            pages.search(0, true, "КОНЕЦ", &cancel).is_err(),
            "cancelled long-field search produced results"
        );
        Ok(())
    }
    #[test]
    fn query_cache_is_single_entry_and_preserves_pagination_and_filter_scope()
    -> Result<(), Box<dyn std::error::Error>> {
        let results: Vec<_> = (0..60).map(|i| json!({"uri":format!("file:///source/{i}"),"name":"Straße","status":if i==59 {"error"} else {"ok"}})).collect();
        let pages = ReportPages::new(Arc::new(json!({"results":results,"requestedSources":[]})));
        let cancel = CancellationToken::new();
        pages.search(0, false, "STRASSE", &cancel)?;
        let second: Value = serde_json::from_str(&pages.search(1, false, "strasse", &cancel)?)?;
        assert_eq!(second["count"], 60);
        assert_eq!(second["rows"][0]["uri"], "file:///source/25");
        let filtered: Value = serde_json::from_str(&pages.search(0, true, "strasse", &cancel)?)?;
        assert_eq!(filtered["count"], 1);
        pages.search(0, false, "missing", &cancel)?;
        let cache = pages.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(
            cache.as_ref().is_some_and(|cache| cache.needle == "missing"
                && !cache.problems
                && cache.rows.is_empty()),
            "missing query must cache an empty unfiltered page"
        );
        Ok(())
    }
    #[test]
    fn empty_and_warning_cancelled_uncertain_results_have_explicit_membership()
    -> Result<(), Box<dyn std::error::Error>> {
        let empty = ReportPages::new(Arc::new(json!({"results":[],"requestedSources":[]})));
        let page: Value = serde_json::from_str(&empty.page(0, true)?)?;
        assert_eq!(page["count"], 0);
        assert_eq!(page["pages"], 1);
        assert_eq!(page["rows"], json!([]));
        let results: Vec<_> = ["ok","warning","cancelled","error"].iter().enumerate().map(|(i,status)| json!({"uri":format!("file:///s/{i}"),"status":status,"uncertain":i==3})).collect();
        let pages = ReportPages::new(Arc::new(json!({"results":results,"requestedSources":[]})));
        let filtered: Value = serde_json::from_str(&pages.page(0, true)?)?;
        assert_eq!(filtered["count"], 3);
        assert_eq!(filtered["rows"][2]["uncertain"], true);
        Ok(())
    }
    #[test]
    fn tree_step_preview_is_bounded_but_search_covers_full_archive() -> Result<(), String> {
        let archive = Arc::new(
            json!({"requestedSources":["file:///tree"],"results":[{"uri":"file:///tree","name":"tree","status":"ok","detail":"done","completedSteps":(0..100).map(|i| json!({"operationId":format!("step-{i}"),"targetUri":format!("file:///out/item-{i}")})).collect::<Vec<_>>()}]}),
        );
        let pages = ReportPages::new(archive.clone());
        let page: Value =
            serde_json::from_str(&pages.page(0, false)?).map_err(|e| e.to_string())?;
        assert_eq!(page["rows"][0]["completedStepCount"], 100);
        assert_eq!(page["rows"][0]["completedSteps"].as_array().ok_or("steps")?.len(), 25);
        assert_eq!(
            archive["results"][0]["completedSteps"].as_array().ok_or("archive steps")?.len(),
            100
        );
        let result: Value =
            serde_json::from_str(&pages.search(0, false, "item-99", &CancellationToken::new())?)
                .map_err(|e| e.to_string())?;
        assert_eq!(result["count"], 1);
        Ok(())
    }
}
