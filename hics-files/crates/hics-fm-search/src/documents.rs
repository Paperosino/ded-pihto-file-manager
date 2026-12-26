//! Bounded, in-process document extraction; no archive entries are written to disk.
use quick_xml::{Reader, events::Event};
use std::io::{Cursor, Read};
use zip::ZipArchive;

const MAX_XML: u64 = 8 * 1024 * 1024;

fn append(output: &mut String, value: &str) {
    let mut n = value.len().min(super::content::OUTPUT.saturating_sub(output.len()));
    while !value.is_char_boundary(n) {
        n -= 1;
    }
    if let Some(part) = value.get(..n) {
        output.push_str(part);
    }
}

fn xml(data: &[u8], odf: bool, out: &mut String, stop: &impl Fn() -> bool) -> Option<()> {
    let mut reader = Reader::from_reader(data);
    let mut depth = 0usize;
    let mut capture = None;
    loop {
        if stop() {
            return None;
        }
        if out.len() >= super::content::OUTPUT {
            return Some(());
        }
        match reader.read_event().ok()? {
            Event::DocType(_) => return None,
            Event::Start(e) => {
                depth += 1;
                if depth > 128 {
                    return None;
                }
                let name = e.local_name();
                if capture.is_none()
                    && (if odf {
                        matches!(name.as_ref(), b"p" | b"h")
                    } else {
                        name.as_ref() == b"t"
                    })
                {
                    capture = Some(depth);
                }
            },
            Event::End(e) => {
                if capture == Some(depth) {
                    capture = None;
                }
                if matches!(e.local_name().as_ref(), b"p" | b"h" | b"si" | b"c" | b"row") {
                    append(out, " ");
                }
                depth = depth.checked_sub(1)?;
            },
            Event::Empty(e)
                if matches!(e.local_name().as_ref(), b"s" | b"tab" | b"br" | b"line-break") =>
            {
                append(out, " ")
            },
            Event::Text(t) if capture.is_some() => append(out, &t.decode().ok()?),
            Event::GeneralRef(reference) if capture.is_some() => {
                let name = reference.decode().ok()?;
                append(out, &quick_xml::escape::unescape(&format!("&{name};")).ok()?);
            },
            Event::CData(t) if capture.is_some() => {
                append(out, std::str::from_utf8(t.as_ref()).ok()?)
            },
            Event::Eof => return (depth == 0).then_some(()),
            _ => {},
        }
    }
}

fn numbered(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(".xml"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

fn office(ext: &str, data: &[u8], stop: &impl Fn() -> bool) -> Option<String> {
    let mut archive = ZipArchive::new(Cursor::new(data)).ok()?;
    if archive.len() > 4096 {
        return None;
    }
    let mut out = String::new();
    let mut budget = MAX_XML;
    let odf = matches!(ext, "odt" | "ods" | "odp");
    for i in 0..archive.len() {
        if stop() {
            return None;
        }
        let entry = archive.by_index(i).ok()?;
        let name = entry.name();
        let selected = match ext {
            "docx" => {
                name == "word/document.xml"
                    || numbered(name, "word/header")
                    || numbered(name, "word/footer")
            },
            "xlsx" => name == "xl/sharedStrings.xml" || numbered(name, "xl/worksheets/sheet"),
            "pptx" => numbered(name, "ppt/slides/slide"),
            _ => odf && name == "content.xml",
        };
        if !selected {
            continue;
        }
        if entry.encrypted() || entry.is_symlink() || entry.size() > budget {
            return None;
        }
        let mut buf = Vec::new();
        entry.take(budget + 1).read_to_end(&mut buf).ok()?;
        budget = budget.checked_sub(buf.len() as u64)?;
        xml(&buf, odf, &mut out, stop)?;
        append(&mut out, " ");
        if out.len() >= super::content::OUTPUT {
            break;
        }
    }
    (!out.trim().is_empty()).then_some(out)
}

pub(super) fn extract(ext: &str, data: &[u8], stop: &impl Fn() -> bool) -> Option<String> {
    if stop() {
        return None;
    }
    if ext != "pdf" {
        return office(ext, data, stop);
    }
    if !data.starts_with(b"%PDF-") {
        return None;
    }
    let doc = lopdf::Document::load_mem(data).ok()?;
    if doc.is_encrypted() || stop() {
        return None;
    }
    let mut out = String::new();
    let pages = doc.page_iter().take(200).count();
    for page in 1..=u32::try_from(pages).ok()? {
        if stop() {
            return None;
        }
        if let Ok(text) = doc.extract_text(&[page]) {
            append(&mut out, &text);
            append(&mut out, " ");
        }
        if out.len() >= super::content::OUTPUT {
            break;
        }
    }
    (!out.trim().is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Json, Result, run};
    use lopdf::{Document, Stream, dictionary};
    use std::io::Write;
    fn pdf() -> Result<Vec<u8>> {
        pdf_pages(1)
    }

    #[test]
    fn xml_text_preserves_numeric_and_named_references() {
        for (odf, input) in [(true, "<p>a&amp;&#x42;</p>"), (false, "<t>a&amp;&#66;</t>")] {
            let mut out = String::new();
            assert_eq!(super::xml(input.as_bytes(), odf, &mut out, &|| false), Some(()));
            assert_eq!(out.trim(), "a&B");
            assert_eq!(
                super::xml(b"<p><t>&unknown;</t></p>", odf, &mut String::new(), &|| false),
                None
            );
        }
    }

    #[test]
    fn large_pdf_has_a_page_budget_and_honours_cancellation() -> Result<()> {
        let pdf = pdf_pages(500)?;
        assert!(
            extract("pdf", &pdf, &|| true).is_none(),
            "cancelled PDF extraction returned content for {} input bytes",
            pdf.len()
        );
        let text = extract("pdf", &pdf, &|| false).ok_or("missing pdf text")?;
        assert_eq!(text.matches("findable").count(), 200);
        Ok(())
    }

    fn pdf_pages(count: u32) -> Result<Vec<u8>> {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica","Encoding"=>"WinAnsiEncoding"});
        let contents = doc.add_object(Stream::new(
            dictionary! {},
            b"BT /F1 12 Tf 10 10 Td (findable) Tj ET".to_vec(),
        ));
        let kids: Vec<lopdf::Object> = (0..count).map(|_| doc.add_object(dictionary!{"Type"=>"Page","Parent"=>pages,"MediaBox"=>vec![0.into(),0.into(),612.into(),792.into()],"Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font}},"Contents"=>contents}).into()).collect();
        doc.objects.insert(
            pages,
            dictionary! {"Type"=>"Pages","Kids"=>kids,"Count"=>i64::from(count)}.into(),
        );
        let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages});
        doc.trailer.set("Root", catalog);
        let mut buf = Vec::new();
        doc.save_to(&mut buf)?;
        Ok(buf)
    }
    fn package(part: &str, xml: &str) -> std::io::Result<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer.start_file("metadata.xml", opts)?;
        writer.write_all(b"<w:t>internalonly</w:t>")?;
        writer.start_file(part, opts)?;
        writer.write_all(xml.as_bytes())?;
        Ok(writer.finish()?.into_inner())
    }
    #[test]
    fn seven_document_formats_through_tantivy() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let root = dir.path();
        for (ext, part, body) in [
            ("docx", "word/document.xml", "<w:p><w:t>find</w:t><w:t>able</w:t></w:p>"),
            ("pptx", "ppt/slides/slide1.xml", "<a:p><a:t>findable</a:t></a:p>"),
            ("xlsx", "xl/sharedStrings.xml", "<si><t>findable</t></si>"),
            ("odt", "content.xml", "<text:p>findable</text:p>"),
            ("ods", "content.xml", "<text:p><text:span>findable</text:span></text:p>"),
            ("odp", "content.xml", "<text:h>findable</text:h>"),
        ] {
            std::fs::write(root.join(format!("sample.{ext}")), package(part, body)?)?;
        }
        std::fs::write(root.join("sample.PDF"), pdf()?)?;
        for bad in ["broken.pdf", "broken.docx"] {
            std::fs::write(root.join(bad), b"findable")?;
        }
        std::fs::write(
            root.join("unrelated.zip"),
            package("word/document.xml", "<w:t>findable</w:t>")?,
        )?;
        std::fs::write(
            root.join("doctype.docx"),
            package("word/document.xml", "<!DOCTYPE t><w:t>findable</w:t>")?,
        )?;
        let query = |q| -> Result<Json> {
            Ok(serde_json::from_str(&run(root, q, Some(cache.path()), true, || false)?)?)
        };
        let result = query("content:findable")?;
        let rows = result["rows"].as_array().ok_or("missing rows")?;
        assert_eq!(rows.len(), 7, "{rows:?}");
        assert!(
            rows.iter().all(|r| r["name"].as_str().is_some_and(|s| s.starts_with("sample."))),
            "index result included a name outside the sample corpus: {rows:?}"
        );
        assert_eq!(query("content:internalonly")?["rows"], serde_json::json!([]));
        assert!(
            extract("pdf", &pdf()?, &|| true).is_none(),
            "pre-cancelled generated PDF must not return extracted content"
        );
        Ok(())
    }
}
