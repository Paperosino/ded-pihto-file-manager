//! Execute one search against the live tree or persistent index.
use super::*;
mod conditions;
mod output;

pub(super) fn run(
    root: &Path,
    text: &str,
    base: Option<&Path>,
    respect: bool,
    cancel: impl Fn() -> bool,
) -> Result<String> {
    let full = text.trim().starts_with("content:");
    let text = text.trim().strip_prefix("content:").unwrap_or(text).trim();
    if full && base.is_none() {
        return Ok(json!({"needsIndex":true,"rows":[]}).to_string());
    }
    if text.len() > 4096 || text.is_empty() {
        return Err("invalid query".into());
    }
    let conditions = if full { None } else { conditions::Conditions::parse(text)? };
    let negative = if full || conditions.is_some() { Vec::new() } else { excluded_names(text)? };
    let base = base.filter(|_| negative.is_empty() && conditions.is_none());
    let text = if !full && text.starts_with("\"-") {
        text.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(text)
    } else {
        text
    };
    let bytes = if full { None } else { byte_pattern(text) };
    let needle = if let Some(raw) = &bytes { hex(raw) } else { folded(text.trim())? };
    if needle.is_empty() || needle.len() > 4096 {
        return Err("invalid query".into());
    }
    let matches = |p: &Path| -> Result<bool> {
        if !negative.is_empty() {
            let name = name_key(p)?;
            return Ok(!negative.iter().any(|term| name.contains(term)));
        }
        if let Some(raw) = &bytes {
            return Ok(filename(p)?.windows(raw.len()).any(|part| part == raw));
        }
        Ok(name_key(p)?.contains(&needle))
    };
    let mut rows = Vec::new();
    let mut scan;
    let mut reused = false;
    let mut resumed = 0;
    let mut refreshed = 0;
    let selection = Scope::exact(root)?;
    let root_fd = &selection.file;
    if let Some(cache) = base {
        let snap = durable::obtain(root, cache, respect, full, false, &cancel)?;
        reused = snap.reused;
        refreshed = snap.refreshed;
        resumed = snap.resumed;
        selection.verify()?;
        if selection.mount != snap.mount {
            return Err("search mount changed".into());
        }
        let schema = snap.index.schema();
        let name = schema.get_field(if bytes.is_some() { "name_raw" } else { "name_ngram" })?;
        let path = schema.get_field("path_bytes")?;
        let key = schema.get_field("file_key")?;
        let identity = schema.get_field(if full { "stamp" } else { "listing" })?;
        // Each search opens a fresh snapshot. follow() already watches for commits.
        // Per-query watcher threads otherwise outlive short queries and exhaust the data limit.
        let reader =
            snap.index.reader_builder().reload_policy(tantivy::ReloadPolicy::Manual).try_into()?;
        let searcher = reader.searcher();
        let chars: Vec<char> = needle.chars().collect();
        let terms: Vec<(Occur, Box<dyn Query>)> = if full {
            let body = schema.get_field("content")?;
            let mut tokenizer = snap.index.tokenizer_for_field(body)?;
            let mut terms = Vec::new();
            tokenizer.token_stream(&needle).process(&mut |token| {
                let term = Term::from_field_text(body, &token.text);
                terms.push((
                    Occur::Must,
                    Box::new(TermQuery::new(term, IndexRecordOption::Basic)) as Box<dyn Query>,
                ));
            });
            if terms.is_empty() || terms.len() > 128 {
                return Err("invalid content query".into());
            }
            terms
        } else {
            chars
                .windows(chars.len().min(3))
                .take(64)
                .map(|w| {
                    let term = Term::from_field_text(name, &w.iter().collect::<String>());
                    (
                        Occur::Must,
                        Box::new(TermQuery::new(term, IndexRecordOption::Basic)) as Box<dyn Query>,
                    )
                })
                .collect()
        };
        let docs = searcher.search(
            &BooleanQuery::new(terms),
            &TopDocs::with_limit(MAX_ROWS + 1).order_by_score(),
        )?;
        scan = snap.scan;
        scan.limited |= docs.len() > MAX_ROWS;
        let mut ranked = Vec::new();
        for (score, address) in docs.into_iter().take(MAX_ROWS) {
            if cancel() {
                return Err("cancelled".into());
            }
            let doc: TantivyDocument = searcher.doc(address)?;
            let bytes = doc.get_first(path).and_then(|v| v.as_bytes()).ok_or("missing path")?;
            let stored_key =
                doc.get_first(key).and_then(|v| v.as_bytes()).ok_or("missing file key")?;
            let p = Path::new(std::ffi::OsStr::from_bytes(bytes));
            if !p.starts_with(root) || (!full && !matches(p)?) {
                continue;
            }
            if !full {
                let stored =
                    doc.get_first(identity).and_then(|v| v.as_bytes()).ok_or("missing listing")?;
                let listing: Listing = serde_json::from_slice(stored)?;
                if stored_key == durable::file_key(listing.device, listing.inode)
                    && visible(root_fd, p.strip_prefix(root)?, &listing)
                {
                    rows.push((p.to_owned(), listing_hit(p, &listing)?));
                } else {
                    scan.coverage.note("stale", p.parent().unwrap_or(root));
                    scan.errors += 1;
                }
                continue;
            }
            let stamp_bytes =
                doc.get_first(identity).and_then(|v| v.as_bytes()).ok_or("missing stamp")?;
            ranked.push((score, p.to_owned(), stamp_bytes.to_vec(), stored_key.to_vec()));
        }
        // Rank before spending the 20-excerpt budget. Segment order must not
        // determine which equally relevant documents get a preview.
        let ranked = output::ordered(
            ranked,
            &|(a, p, ..), (b, q, ..)| {
                b.total_cmp(a).then_with(|| result_key(p).cmp(&result_key(q)))
            },
            &cancel,
        )?;
        for (score, path, expected, key) in ranked {
            if cancel() {
                return Err("cancelled".into());
            }
            let p = path.as_path();
            if let Ok(m) = p.symlink_metadata() {
                if key != durable::file_key(m.dev(), m.ino())
                    || expected != serde_json::to_vec(&stamp(&m))?
                {
                    scan.coverage.note("stale", p.parent().unwrap_or(root));
                    scan.errors += 1;
                    continue;
                }
                let relative = p.strip_prefix(root)?;
                let Some(file) = content::open(root_fd, relative, &m) else {
                    scan.coverage.note("stale", p.parent().unwrap_or(root));
                    scan.errors += 1;
                    continue;
                };
                let mut row = hit(p, &m)?;
                presentation::explain(&mut row, "", Some(score))?;
                if rows.len() < 20
                    && let Some(text) = content::read_verified(cache, file, relative, &m, &cancel)?
                {
                    row.as_object_mut()
                        .ok_or("invalid search hit")?
                        .insert("snippet".into(), Json::String(content::snippet(&text, &needle)));
                }
                rows.push((path, row));
            } else {
                scan.coverage.note("stale", p.parent().unwrap_or(root));
                scan.errors += 1;
            }
        }
    } else {
        let mut hidden = 0;
        let notes = coverage::Coverage::default();
        scan = walk(None, root, respect, &cancel, None, 32, |p, m, _| {
            if p == root {
                return Ok(true);
            }
            let matched = if let Some(filters) = &conditions {
                match filters.matches(root_fd, p.strip_prefix(root)?, m) {
                    Ok(value) => value,
                    Err(SearchError::Io(error)) => {
                        recovery::check(&error)?;
                        notes.note("skipped", p.parent().unwrap_or(root));
                        hidden += 1;
                        return Ok(true);
                    },
                    Err(error) => return Err(error),
                }
            } else {
                matches(p)?
            };
            if matched {
                if rows.len() == MAX_ROWS {
                    return Ok(false);
                }
                if visible(root_fd, p.strip_prefix(root)?, &Listing::from(m)) {
                    rows.push((p.to_owned(), hit(p, m)?));
                } else {
                    notes.note("skipped", p.parent().unwrap_or(root));
                    hidden += 1;
                }
            }
            Ok(true)
        })?;
        scan.errors += hidden;
        for (reason, path) in notes.entries() {
            scan.coverage.note(reason, &path);
        }
    }
    selection.verify()?;
    if !full {
        let term = if conditions.is_none() && negative.is_empty() && bytes.is_none() {
            needle.as_str()
        } else {
            ""
        };
        for (_, row) in &mut rows {
            if cancel() {
                return Err(SearchError::Cancelled);
            }
            presentation::explain(row, term, None)?;
        }
        rows = output::ordered(rows, &|(a, _), (b, _)| result_key(a).cmp(&result_key(b)), &cancel)?;
    }
    let mut hits = Vec::with_capacity(rows.len());
    for (_, row) in rows {
        if cancel() {
            return Err(SearchError::Cancelled);
        }
        hits.push(row);
    }
    let mut report = json!({"partial":base.is_none() || scan.incomplete(),"scanIncomplete":scan.incomplete(),"errors":scan.errors,"skipped":scan.skipped,"denied":scan.denied,"visited":scan.entries,"limited":scan.limited,"excluded":scan.excluded,"indexed":base.is_some(),"reused":reused,"refreshed":refreshed,"resumed":resumed,"content":full});
    report["coverage"] = scan.coverage.report(&selection)?;
    report["nameOnly"] = Json::Bool(!full && conditions.is_none());
    report["rows"] = Json::Array(hits);
    if !full && base.is_some() && negative.is_empty() && bytes.is_none() {
        provider::supplement(root, text, &mut report, &cancel);
    }
    if cancel() {
        return Err(SearchError::Cancelled);
    }
    output::encode(&report, &cancel)
}

#[cfg(test)]
mod tests {
    //! On-disk search acceptance. Every case owns its corpus and catalog.
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    fn query(root: &Path, cache: Option<&Path>, q: &str) -> Result<Json> {
        Ok(serde_json::from_str(&run(root, q, cache, true, || false)?)?)
    }

    #[test]
    fn unicode_and_bytes_survive_reopen_and_refresh() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let (r, c) = (root.path(), cache.path());
        fs::write(r.join("Квартальныи\u{306}-ЁЖ-Straße.txt"), b"")?;
        fs::write(r.join(std::ffi::OsString::from_vec(b"\xff.txt".to_vec())), b"")?;
        fs::write(r.join(std::ffi::OsString::from_vec(b"\xfe.txt".to_vec())), b"")?;
        for (q, count) in [
            ("артал", 1),
            ("КВАРТАЛЬНЫЙ", 1),
            ("ёж", 1),
            ("е\u{308}ж", 1),
            ("STRASSE", 1),
            ("�.txt", 2),
            (r"\xff", 1),
        ] {
            let a = query(r, Some(c), q)?;
            assert_eq!(a["rows"].as_array().map(Vec::len), Some(count), "{q}");
            assert_eq!(a["rows"], query(r, None, q)?["rows"]);
        }
        assert!(
            query(r, Some(c), r"\xff")?["rows"][0]["uri"]
                .as_str()
                .is_some_and(|s| s.ends_with("/%FF.txt")),
            "raw FF query did not locate percent-encoded FF.txt after reopening"
        );
        fs::write(r.join("квартальный-2"), b"")?;
        let refreshed = query(r, Some(c), "АРТАЛ")?;
        assert_eq!(refreshed["refreshed"], 1);
        assert_eq!(refreshed["rows"].as_array().map(Vec::len), Some(2));
        Ok(())
    }

    #[test]
    fn old_version_and_corrupt_segment_rebuild_both_catalogs() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        fs::write(root.path().join("needle.txt"), b"needle")?;
        for (slot, text) in [("catalog-v3", "needle"), ("text-v3", "content:needle")] {
            let dir = cache.path().join(slot);
            let search = || query(root.path(), Some(cache.path()), text);
            let expected = search()?["rows"].clone();
            assert_eq!(expected.as_array().map(Vec::len), Some(1));
            let meta = dir.join("meta.json");
            let mut doc: Json = serde_json::from_slice(&fs::read(&meta)?)?;
            let mut payload: Json =
                serde_json::from_str(doc["payload"].as_str().ok_or("missing payload")?)?;
            payload["version"] = json!(VERSION - 1);
            doc["payload"] = Json::String(payload.to_string());
            fs::write(&meta, doc.to_string())?;
            for damage in [false, true] {
                if damage {
                    let segment = fs::read_dir(&dir)?
                        .filter_map(|e| e.ok())
                        .map(|e| e.path())
                        .find(|p| p.extension().is_some_and(|ext| ext == "idx"))
                        .ok_or("missing segment")?;
                    let mut bytes = fs::read(&segment)?;
                    bytes[0] ^= 1;
                    fs::write(segment, bytes)?;
                }
                let result = search()?;
                assert_eq!(result["reused"], false);
                assert_eq!(result["rows"], expected);
                assert_eq!(search()?["reused"], true);
            }
        }
        Ok(())
    }

    #[test]
    fn private_catalogs_on_create_and_reopen() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        fs::write(root.path().join("needle.txt"), b"needle")?;
        for (slot, text) in [("catalog-v3", "needle"), ("text-v3", "content:needle")] {
            let dir = cache.path().join(slot);
            for reused in [false, true] {
                assert_eq!(query(root.path(), Some(cache.path()), text)?["reused"], reused);
                assert_eq!(dir.metadata()?.mode() & 0o777, 0o700);
                for entry in fs::read_dir(&dir)? {
                    let entry = entry?;
                    assert_eq!(entry.metadata()?.mode() & 0o777, 0o600, "{:?}", entry.file_name());
                }
                if reused {
                    continue;
                }
                fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
                fs::set_permissions(dir.join("meta.json"), fs::Permissions::from_mode(0o644))?;
            }
        }
        Ok(())
    }

    #[test]
    fn rescan_without_events_reconciles_burst() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let search = || query(root.path(), Some(cache.path()), "content:needle");
        let p = root.path().join("initial.txt");
        fs::write(&p, b"needle")?;
        assert_eq!(search()?["rows"].as_array().map(Vec::len), Some(1));
        // No watcher attached. Rewrite without changing the length.
        fs::write(p, b"absent")?;
        for n in 0..256 {
            let path = root.path().join(format!("entry-{n}.txt"));
            fs::write(&path, b"needle")?;
            if n % 2 == 0 {
                fs::remove_file(path)?;
            }
        }
        let result = search()?;
        assert_eq!(result["refreshed"], 1);
        assert_eq!(result["rows"].as_array().map(Vec::len), Some(128));
        assert_eq!(search()?["rows"], result["rows"]);
        Ok(())
    }

    #[test]
    fn effective_index_worker_priority() -> Result<()> {
        std::thread::spawn(|| -> Result<()> {
        lower_priority();
        let root = tempfile::tempdir()?;
        for i in 0..32 {
            fs::write(root.path().join(i.to_string()), b"")?;
        }
        let mut measured = false;
        let scan = walk(None, root.path(), true, &|| false, None, 32, |_, _, _| {
            if !measured {
                let (nice, prio) = hics_fm_backend_local::linux::worker_priority();
                assert!(
                    nice >= 10,
                    "index worker nice value {nice} is above the priority budget (minimum nice 10)"
                );
                assert_eq!(prio >> 13, 3);
                eprintln!("index worker nice={nice}, ioprio class={}", prio >> 13);
                measured = true;
            }
            Ok(true)
        })?;
        assert!(
            measured && !scan.incomplete(),
            "priority sample missing or scan incomplete: sampled={measured}"
        );
        Ok(())
    })
    .join()
    .map_err(|_| "priority test failed")?
    }

    #[test]
    fn exact_limit_is_not_truncation() -> Result<()> {
        let root = tempfile::tempdir()?;
        for n in 0..10_000 {
            fs::File::create_new(root.path().join(format!("hit-{n}")))?;
        }
        for truncated in [false, true] {
            if truncated {
                fs::File::create_new(root.path().join("hit-extra"))?;
            }
            let report = query(root.path(), None, "hit-")?;
            assert_eq!(report["rows"].as_array().map(Vec::len), Some(10_000));
            assert_eq!(report["limited"], truncated);
        }
        Ok(())
    }

    #[test]
    fn gitignore_policy_reopens_in_isolated_home() -> Result<()> {
        if env::var_os("HICS_TEST_IGNORE_ROOT").is_none() {
            let dir = tempfile::tempdir()?;
            let output = std::process::Command::new(env::current_exe()?)
                .args([
                    "--exact",
                    "execution::tests::gitignore_policy_reopens_in_isolated_home",
                    "--nocapture",
                ])
                .env("HOME", dir.path())
                .env("XDG_CONFIG_HOME", dir.path().join("config"))
                .env("HICS_TEST_IGNORE_ROOT", "1")
                .output()?;
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "{output:?}"
            );
            return Ok(());
        }
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        // The child has a private home. Use an independent temp config for the test.
        let cfg = PathBuf::from(env::var_os("XDG_CONFIG_HOME").ok_or("config")?);
        fs::create_dir(&cfg)?;
        fs::create_dir_all(cfg.join("git"))?;
        fs::create_dir_all(cfg.join("hics-fm"))?;
        for name in ["visible.txt", "local.txt", "global.txt"] {
            fs::write(root.path().join(name), b"")?;
        }
        fs::write(root.path().join(".gitignore"), b"local.txt\n")?;
        let check = |expected| -> Result<()> {
            let (_, respect) = settings(&SearchPaths::from_environment()?)?;
            for index in [None, Some(cache.path())] {
                let report: Json =
                    serde_json::from_str(&run(root.path(), ".txt", index, respect, || false)?)?;
                assert_eq!(report["rows"].as_array().map(Vec::len), Some(expected));
            }
            Ok(())
        };
        check(2)?;
        fs::write(cfg.join("git/ignore"), "global.txt\n")?;
        check(1)?;
        fs::write(
            cfg.join("hics-fm/config.toml"),
            "version = 1\n[search]\nrespect_gitignore=false\n",
        )?;
        check(3)?;
        Ok(())
    }

    #[test]
    fn only_known_schema_and_boolean_flags_can_enable_indexing() -> Result<()> {
        assert_eq!(super::search_policy("version=1")?, (true, true));
        assert_eq!(
            super::search_policy(
                "version=1\nsearch.index.enabled=false\nsearch.respect_gitignore=false"
            )?,
            (false, false)
        );
        for bad in [
            "version=2",
            "search.index.enabled=true",
            "version=1\nsearch.index.enabled=1",
            "version=1\nsearch=false",
        ] {
            assert!(super::search_policy(bad).is_err(), "{bad}");
        }
        Ok(())
    }

    #[test]
    fn stable_raw_ties_and_first_twenty_excerpts_on_reopen() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let mut expected = Vec::new();
        for dir in ["a", "a-", "b"] {
            let folder = root.path().join(dir);
            fs::create_dir(&folder)?;
            for n in (0..8).rev() {
                let path = folder.join(format!("item-{n}.txt"));
                fs::write(&path, b"needle")?;
                expected.push(path);
            }
        }
        expected.sort_by_key(|p| (p.file_name().map(|n| n.to_owned()), p.as_os_str().to_owned()));
        let expected = expected
            .iter()
            .map(|p| Uri::from_absolute_bytes(p.as_os_str().as_bytes()).map(|u| u.to_string()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for term in ["item-", "content:needle"] {
            for _ in 0..10 {
                let response = query(root.path(), Some(cache.path()), term)?;
                let rows = response["rows"].as_array().ok_or("missing results")?;
                assert_eq!(rows.len(), expected.len());
                for (index, row) in rows.iter().enumerate() {
                    assert_eq!(row["uri"], expected[index]);
                    assert_eq!(row["snippet"] == "needle", term == "content:needle" && index < 20);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn nested_mount_and_symlink_are_excluded() -> Result<()> {
        let fixture = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let root = if let Some(base) = env::var_os("HICS_TEST_SEARCH_PRIVATE_MOUNT") {
            let root = PathBuf::from(base);
            let mount = root.join("nested");
            assert_ne!(mount_id(&root), mount_id(&mount));
            assert_eq!(fs::metadata(&root)?.dev(), fs::metadata(&mount)?.dev());
            assert!(
                mount.join("match-hidden.txt").is_file(),
                "excluded nested mount lost its sentinel under {mount:?}"
            );
            root
        } else {
            let root = fixture.path().join("root");
            let outside = fixture.path().join("outside");
            fs::create_dir(&root)?;
            fs::create_dir(&outside)?;
            fs::write(root.join("match.txt"), b"needle")?;
            fs::write(outside.join("match-hidden.txt"), b"needle")?;
            std::os::unix::fs::symlink(outside, root.join("alias"))?;
            root
        };
        for (base, term) in
            [(None, "match"), (Some(cache.path()), "match"), (Some(cache.path()), "content:needle")]
        {
            let report = query(&root, base, term)?;
            let rows = report["rows"].as_array().ok_or("no rows")?;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["name"], "match.txt");
        }
        Ok(())
    }

    #[test]
    fn revoked_read_access_is_not_a_cached_grant() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let path = root.path().join("restricted.txt");
        fs::write(&path, "specificphrase")?;
        let r = root.path();
        let c = Some(cache.path());
        for term in ["restricted", "content:specificphrase"] {
            assert_eq!(
                query(r, c, term)?["rows"].as_array().map(Vec::len),
                Some(1),
                "readable fixture for {term}"
            );
        }
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000))?;
        if fs::File::open(&path).is_ok() {
            return Err("permission test requires an unprivileged user".into());
        }
        let file = fs::File::open(r)?;
        let metadata = path.metadata()?;
        assert!(
            content::open(&file, Path::new("restricted.txt"), &metadata).is_none(),
            "deny extraction after chmod"
        );
        for (base, term) in [(None, "restricted"), (c, "restricted"), (c, "content:specificphrase")]
        {
            let answer = query(r, base, term)?;
            assert_eq!(answer["rows"], json!([]), "do not disclose {term} after chmod: {answer}");
        }
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        assert_eq!(
            query(r, c, "restricted")?["rows"].as_array().map(Vec::len),
            Some(1),
            "restored permissions"
        );
        Ok(())
    }

    #[test]
    fn only_negative_terms_and_quoted_leading_minus() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        for name in ["temp.log", "image.JPG", "keep.txt", "-temp"] {
            fs::write(root.path().join(name), [])?;
        }
        for base in [None, Some(cache.path())] {
            let answer = query(root.path(), base, "-temp -name:jpg")?;
            assert_eq!(
                answer["rows"].as_array().map(Vec::len),
                Some(1),
                "negative-only query: {answer}"
            );
            assert_eq!(answer["rows"][0]["name"], "keep.txt", "both exclusions apply");
            let literal = query(root.path(), base, "\"-temp\"")?;
            assert_eq!(literal["rows"][0]["name"], "-temp", "quoted literal");
        }
        Ok(())
    }

    #[test]
    fn unavailable_index_falls_back_only_for_names_and_respects_cancellation() -> Result<()> {
        let root = tempfile::tempdir()?;
        fs::write(root.path().join("needle"), "needle")?;
        let lookup = |q: &str, cancel: bool| {
            with_fallback(root.path(), q, Err("broken cache".into()), true, || cancel)
        };
        let response: Json = serde_json::from_str(&lookup("needle", false)?)?;
        assert_eq!(response["indexUnavailable"], true, "warn about failure");
        assert_eq!(response["indexed"], false, "walk source");
        assert_eq!(response["rows"][0]["name"], "needle", "walk after failure");
        assert!(lookup("content:needle", false).is_err(), "no silent downgrade to name matching");
        assert!(lookup("needle", true).is_err(), "cancelled query cannot fall back");
        assert_eq!(
            query(root.path(), None, "content:needle")?["needsIndex"],
            true,
            "disabled index prompt"
        );
        Ok(())
    }

    #[test]
    fn marker_cycles_and_cancelled_traversal() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let r = root.path();
        fs::create_dir(r.join("skip"))?;
        fs::write(r.join("skip/.hics-noindex"), [])?;
        fs::write(r.join("skip/match"), [])?;
        fs::write(r.join("match"), [])?;
        std::os::unix::fs::symlink(r, r.join("loop"))?;
        for base in [None, Some(cache.path())] {
            let hits = query(r, base, "match")?;
            assert_eq!(
                hits["rows"].as_array().map(Vec::len),
                Some(1),
                "excluded subtree or cycle: {hits}"
            );
        }
        let stop = std::cell::Cell::new(false);
        let start = Instant::now();
        let outcome = walk(None, r, true, &|| stop.get(), None, 32, |_, _, _| {
            stop.set(true);
            Ok(true)
        });
        assert_eq!(
            outcome.err().map(|e| e.to_string()).as_deref(),
            Some("cancelled"),
            "next entry observes cancellation"
        );
        assert!(
            start.elapsed() < Duration::from_millis(100),
            "local cancellation took {:?}",
            start.elapsed()
        );
        Ok(())
    }

    #[test]
    fn cancel_disk_walk() -> Result<()> {
        // Regular CI uses a compact fixture; scripts/test-search-cancel.py supplies 500k.
        let small = tempfile::tempdir()?;
        let (root, threshold) = if let Some(root) = env::var_os("HICS_SEARCH_CANCEL_ROOT") {
            (PathBuf::from(root), 5000)
        } else {
            for i in 0..50 {
                fs::write(small.path().join(i.to_string()), [])?;
            }
            (small.path().to_owned(), 10)
        };
        let mut measurements = Vec::new();
        for _ in 0..5 {
            let signal = std::sync::OnceLock::new();
            let outcome = std::thread::scope(|scope| {
                let (send, recv) = std::sync::mpsc::sync_channel(0);
                let (ack, ready) = std::sync::mpsc::sync_channel(0);
                let stop = &signal;
                scope.spawn(move || {
                    if recv.recv().is_ok() {
                        stop.get_or_init(Instant::now);
                        let _ = ack.send(());
                    }
                });
                let mut seen = 0;
                walk(None, &root, true, &|| signal.get().is_some(), None, 32, |_, _, _| {
                    seen += 1;
                    if seen == threshold {
                        send.send(()).map_err(|_| "test receiver dropped")?;
                        ready.recv().map_err(|_| "test sender dropped")?;
                    }
                    Ok(true)
                })
            });
            let elapsed = signal.get().ok_or("cancellation threshold not reached")?.elapsed();
            assert_eq!(
                outcome.err().map(|e| e.to_string()).as_deref(),
                Some("cancelled"),
                "traversal must stop after {threshold} visits"
            );
            measurements.push(elapsed);
            assert!(
                elapsed < Duration::from_millis(100),
                "stop after {threshold} visits: {elapsed:?}"
            );
        }
        eprintln!("walk cancellation after {threshold} entries: {measurements:?}");
        Ok(())
    }

    #[test]
    fn refuse_remote_and_unknown_filesystem_types() {
        for kind in [0x6969, 0xff53_4d42, 0xfe53_4d42, 0x6573_5546, 0x0102_1997, 0] {
            assert!(!local_filesystem(kind), "network, FUSE or unknown fs type {kind:#x}");
        }
        assert!(
            local_filesystem(0xef53) && local_filesystem(0x9123_683e),
            "ext4 and btrfs eligible"
        );
    }

    #[test]
    fn binary_exif_is_not_full_text() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        // APP1 header with a synthetic GPS sentinel. No private camera data.
        fs::write(
            root.path().join("photo.jpg"),
            b"\xff\xd8\xff\xe1\x00\x1cExif\0\0II*\0GPSsecretmarker\xff\xd9",
        )?;
        fs::write(root.path().join("control.txt"), "GPSsecretmarker")?;
        let name = query(root.path(), Some(cache.path()), "photo")?;
        assert_eq!(name["rows"][0]["name"], "photo.jpg", "binary still searchable by name");
        let results = query(root.path(), Some(cache.path()), "content:gpssecretmarker")?;
        assert_eq!(
            results["rows"].as_array().map(Vec::len),
            Some(1),
            "only plain text is extracted"
        );
        assert_eq!(results["rows"][0]["name"], "control.txt", "no EXIF data in text results");
        Ok(())
    }

    #[test]
    fn busy_index_walk_is_marked_partial_and_recovers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        fs::write(dir.path().join("needle.txt"), b"needle")?;
        let search = || -> Result<Json> {
            Ok(serde_json::from_str(&with_fallback(
                dir.path(),
                "needle",
                Ok(cache.path().into()),
                true,
                || false,
            )?)?)
        };
        let guard = durable::exclusive(cache.path())?;
        let busy = search()?;
        assert_eq!(busy["indexUnavailable"], true, "guarded index must not admit another writer");
        let disabled = query(dir.path(), None, "needle")?;
        for report in [&busy, &disabled] {
            assert_eq!(
                report["partial"], true,
                "name-only walk must disclose its limited coverage"
            );
            assert_eq!(report["scanIncomplete"], false, "a complete traversal has no scan error");
            assert_eq!(report["indexed"], false, "fallback must not claim indexed results");
            assert_eq!(report["rows"][0]["name"], "needle.txt", "live match must be available");
        }
        drop(guard);
        let restored = search()?;
        assert_eq!(restored["indexed"], true, "new query after writer exits must regain index");
        assert_eq!(restored["partial"], false, "fresh complete index clears fallback state");
        Ok(())
    }

    #[test]
    fn inode_term_survives_bulk_rename_and_preserves_aliases() -> Result<()> {
        use tantivy::{Term, collector::Count};
        let root = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let dir = root.path();
        for i in 0..1000 {
            fs::write(dir.join(format!("oldneedle{i}")), b"file")?;
        }
        let observed = dir.join("oldneedle0").metadata()?;
        let key = [observed.dev().to_be_bytes(), observed.ino().to_be_bytes()].concat();
        let hits = || -> Result<usize> {
            let idx = Index::open_in_dir(cache.path().join("catalog-v3"))?;
            let field = idx.schema().get_field("file_key")?;
            let term =
                TermQuery::new(Term::from_field_bytes(field, &key), IndexRecordOption::Basic);
            Ok(idx.reader()?.searcher().search(&term, &Count)?)
        };
        let search = |s| query(dir, Some(cache.path()), s);
        assert_eq!(
            search("oldneedle")?["rows"].as_array().map(Vec::len),
            Some(1000),
            "initial 1000 names"
        );
        assert_eq!(hits()?, 1, "single initial document for observed dev/ino");
        for i in 0..1000 {
            fs::rename(dir.join(format!("oldneedle{i}")), dir.join(format!("newneedle{i}")))?;
        }
        let report = search("newneedle")?;
        assert_eq!(
            report["rows"].as_array().map(Vec::len),
            Some(1000),
            "1000 new names after refresh"
        );
        assert_eq!(report["reused"], true, "rename refresh should reuse the catalog");
        assert_eq!(search("oldneedle")?["rows"], json!([]), "no stale aliases after 1000 renames");
        assert_eq!(hits()?, 1, "renamed file has one document for original key");
        fs::hard_link(dir.join("newneedle0"), dir.join("aliasneedle"))?;
        assert_eq!(
            search("aliasneedle")?["rows"].as_array().map(Vec::len),
            Some(1),
            "hardlink is discoverable"
        );
        assert_eq!(hits()?, 2, "both distinct directory entries share the same identity term");
        fs::remove_file(dir.join("newneedle0"))?;
        fs::write(dir.join("newneedle0"), b"replacement")?;
        let _report = search("needle")?;
        assert_eq!(hits()?, 1, "replacement does not inherit the still-live original key");
        Ok(())
    }

    #[test]
    fn name_search_does_not_wait_for_pending_commit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        fs::write(dir.path().join("needle.txt"), b"data")?;
        let _baseline = query(dir.path(), Some(cache.path()), "needle")?;
        let guard = durable::exclusive(cache.path())?;
        let index = Index::open_in_dir(cache.path().join("catalog-v3"))?;
        let mut writer = index.writer_with_num_threads::<TantivyDocument>(1, 20_000_000)?;
        let commit = writer.prepare_commit()?;
        let start = Instant::now();
        let answer: Json = serde_json::from_str(&with_fallback(
            dir.path(),
            "needle",
            Ok(cache.path().into()),
            true,
            || false,
        )?)?;
        let elapsed = start.elapsed();
        assert_eq!(
            answer["rows"][0]["name"], "needle.txt",
            "live hit while prepared commit holds catalog"
        );
        assert_eq!(answer["partial"], true, "report fallback during commit");
        assert!(
            elapsed < Duration::from_millis(200),
            "one-file search with pending commit took {elapsed:?}, expected <200ms"
        );
        commit.abort()?;
        drop(guard);
        Ok(())
    }

    #[test]
    fn marker_restricts_existing_index_and_nested_search_even_when_dangling() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let root = dir.path();
        let folder = root.join("private");
        let nested = folder.join("nested");
        fs::create_dir_all(&nested)?;
        fs::write(nested.join("token.txt"), b"secret")?;
        fs::write(root.join("token.txt"), b"public")?;
        let marker = folder.join(".hics-noindex");
        let count = |p: &Path, base, expected| -> Result<()> {
            let report = query(p, base, "token.txt")?;
            assert_eq!(
                report["rows"].as_array().map(Vec::len),
                Some(expected),
                "opt-out search at {p:?}, cache={base:?}, report={report}"
            );
            Ok(())
        };
        count(root, Some(cache.path()), 2)?;
        std::os::unix::fs::symlink("missing", &marker)?;
        for base in [None, Some(cache.path())] {
            count(root, base, 1)?;
            count(&nested, base, 0)?;
        }
        fs::remove_file(marker)?;
        count(root, Some(cache.path()), 2)?;
        let bad = root.join("token.txt");
        assert_eq!(
            marker_present(&bad).err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotADirectory),
            "a lookup under the regular file {bad:?} must not mean marker absent"
        );
        Ok(())
    }

    #[test]
    fn unavailable_root_hides_old_index() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("tree");
        let paths = SearchPaths::new(dir.path().join("config"), dir.path().join("cache"))?;
        fs::create_dir(&root)?;
        fs::write(root.join("found.txt"), b"doc")?;
        let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
        let read = || -> Result<Json> {
            Ok(serde_json::from_str(&search(&paths, uri.as_str(), "found", false, || false)?)?)
        };
        let first = read()?;
        assert_eq!(first["indexed"], true);
        assert_eq!(first["rows"].as_array().map(Vec::len), Some(1));
        fs::write(root.join(".hics-noindex"), b"")?;
        let disabled = read()?;
        assert_eq!(disabled["rootUnavailable"], true);
        assert_eq!(disabled["rows"], json!([]));
        fs::rename(&root, dir.path().join("gone"))?;
        let gone = read()?;
        assert_eq!(gone["rootUnavailable"], true);
        assert_eq!(gone["rows"], json!([]));
        Ok(())
    }

    #[test]
    fn cancelled_index_clear_keeps_unvisited_slots_and_releases_lock() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let paths = SearchPaths::new(tmp.path().join("config"), tmp.path().join("cache"))?;
        let cache = private_cache(&paths)?;
        for name in [".catalog-one", ".catalog-two"] {
            fs::create_dir(cache.join(name))?;
            fs::write(cache.join(name).join(".hics-index"), [])?;
        }
        let remaining = || -> std::io::Result<usize> {
            let mut count = 0;
            for entry in fs::read_dir(&cache)? {
                let name = entry?.file_name();
                if name == ".catalog-one" || name == ".catalog-two" {
                    count += 1;
                }
            }
            Ok(count)
        };
        let result = crate::clear_index_until(&paths, || remaining().is_ok_and(|n| n < 2));
        assert!(matches!(result, Err(SearchError::Cancelled)), "ignored stop: {result:?}");
        assert_eq!(remaining()?, 1, "stop must preserve the second staging slot");
        crate::clear_index(&paths)?;
        assert_eq!(remaining()?, 0, "retry left a staging entry behind");
        Ok(())
    }

    #[test]
    fn usage_and_purge_owned_staging() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let paths = SearchPaths::new(tmp.path().join("config"), tmp.path().join("cache"))?;
        let cache = private_cache(&paths)?;
        let mut expected = Vec::new();
        for (name, slot, text) in
            [("alpha", "catalog-v3", "needle"), ("beta", "text-v3", "content:needle")]
        {
            let root = tmp.path().join(name);
            fs::create_dir(&root)?;
            fs::write(root.join("needle.txt"), "needle")?;
            query(&root, Some(&cache), text)?;
            let mut bytes = 0;
            for entry in fs::read_dir(cache.join(slot))? {
                bytes += entry?.metadata()?.len();
            }
            expected.push(json!({"root":root,"bytes":bytes.to_string()}));
        }
        let steps = std::cell::Cell::new(0);
        let aborted = index_usage_until(&paths, || {
            steps.set(steps.get() + 1);
            steps.get() >= 4
        });
        assert!(
            matches!(aborted, Err(SearchError::Cancelled)),
            "partial usage returned: {aborted:?}"
        );
        let report: Json = serde_json::from_str(&index_usage(&paths)?)?;
        assert_eq!(report, json!(expected));
        let interrupted = cache.join(".catalog-interrupted");
        let foreign = cache.join(".catalog-unrelated");
        fs::create_dir(&interrupted)?;
        fs::create_dir(&foreign)?;
        fs::write(interrupted.join(".hics-index"), [])?;
        fs::write(interrupted.join("index-wal"), "records")?;
        fs::write(cache.join("text-v3/segment.tmp"), "private")?;
        clear_index(&paths)?;
        assert_eq!(index_usage(&paths)?, "[]");
        assert_eq!(fs::read_dir(&cache)?.count(), 1);
        assert!(foreign.is_dir(), "unmarked directory was removed");
        Ok(())
    }

    #[test]
    fn branch_depth_bytes_exclusions_and_cancellation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("tree");
        let paths = SearchPaths::new(dir.path().join("config"), dir.path().join("cache"))?;
        let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
        fs::create_dir_all(root.join("a/b"))?;
        fs::write(root.join(".gitignore"), "private.txt\n")?;
        fs::write(root.join("private.txt"), "skip")?;
        fs::write(
            root.join("a/b").join(std::ffi::OsString::from_vec(b"raw-\xff\n".to_vec())),
            b"",
        )?;
        std::os::unix::fs::symlink(&root, root.join("a/b/loop"))?;
        let list = || -> Result<Json> {
            Ok(serde_json::from_str(&branch(&paths, uri.as_str(), || false)?)?)
        };
        let report = list()?;
        let rows = report["rows"].as_array().ok_or("missing rows")?;
        assert_eq!(rows.len(), 4, "{report}");
        assert!(
            rows.iter().any(|r| r["depth"] == 3
                && r["path"].as_str().is_some_and(|s| s.ends_with(r"/a/b/raw-\xff\n"))),
            "missing escaped branch path at depth three: {report}"
        );
        assert!(
            rows.iter().all(|r| r["name"] != "private.txt"),
            "ignored file was visible: {report}"
        );
        fs::create_dir_all(paths.config.join("hics-fm"))?;
        fs::write(
            paths.config.join("hics-fm/config.toml"),
            "version=1\nsearch.respect_gitignore=false\n",
        )?;
        assert!(
            list()?["rows"].as_array().ok_or("no rows")?.iter().any(|r| r["name"] == "private.txt"),
            "disabled ignore still filtered private.txt"
        );
        assert!(
            branch(&paths, uri.as_str(), || true).is_err(),
            "cancelled branch must not publish"
        );
        assert_eq!(
            paths.cache.symlink_metadata().map_err(|e| e.kind()).err(),
            Some(std::io::ErrorKind::NotFound),
            "branch must leave the index cache absent"
        );
        Ok(())
    }
}
