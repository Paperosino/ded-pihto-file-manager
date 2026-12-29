//! Read only the name and object kind. Preserve separators in the filename.
pub(super) fn parse(line: &str, mlsd: bool) -> Option<(String, bool)> {
    if mlsd {
        let (facts, name) = line.split_once(' ')?;
        let kind = facts
            .split(';')
            .filter_map(|fact| fact.split_once('='))
            .find(|(key, _)| key.eq_ignore_ascii_case("type"))?
            .1;
        if kind.eq_ignore_ascii_case("file") || kind.eq_ignore_ascii_case("dir") {
            return Some((name.to_owned(), kind.eq_ignore_ascii_case("dir")));
        }
        return None;
    }
    if let Some(eplf) = line.strip_prefix('+') {
        let (facts, name) = eplf.split_once('\t')?;
        let dir = facts.split(',').any(|s| s == "/");
        return (dir || facts.split(',').any(|s| s == "r")).then(|| (name.to_owned(), dir));
    }
    // VMS names carry a version. Keep it on RETR, strip .DIR;version on CWD.
    if let Some((name, version)) = line.split_whitespace().next()?.rsplit_once(';') {
        if version.parse::<u32>().is_ok() && !name.is_empty() {
            return Some(if let Some(folder) = name.strip_suffix(".DIR") {
                (folder.to_owned(), true)
            } else {
                (format!("{name};{version}"), false)
            });
        }
    }
    // A name-only NLST fallback must not turn a malformed LIST line into a file.
    use suppaftp::list::ListParser;
    let file = ListParser::parse_posix(line).or_else(|_| ListParser::parse_dos(line)).ok()?;
    (!file.is_symlink()).then(|| (file.name().to_owned(), file.is_directory()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_list_dialects_and_mlsd() {
        for (line, name, dir) in [
            ("-rw-r--r-- 1 ftp ftp 6 Jan 01 2025 test file", "test file", false),
            ("04-08-14  03:09PM  <DIR> docs", "docs", true),
            ("+i31.41,m824255902,r,s10376,\tread me", "read me", false),
            ("DOCS.DIR;1 1 1-JAN-2025 10:30 [TEST] (RWED,RWED,RE,RE)", "DOCS", true),
            ("DATA.TXT;2 10 1-JAN-2025 10:30 [TEST] (RWED,RWED,RE,RE)", "DATA.TXT;2", false),
        ] {
            assert_eq!(parse(line, false), Some((name.to_string(), dir)));
        }
        assert_eq!(parse("Size=1;Type=file; x; y", true), Some(("x; y".into(), false)));
        assert_eq!(parse("garbage", false), None);
        assert_eq!(parse("type=unknown; test", true), None);
    }
}
