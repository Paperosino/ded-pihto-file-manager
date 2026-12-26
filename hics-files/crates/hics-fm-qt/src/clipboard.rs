//! Worker-side native file-clipboard formatting, shared with the pure Rust parser.
#[cxx::bridge(namespace = "hics")]
mod ffi {
    struct FileClipboardPayload {
        uri_list: Vec<u8>,
        gnome: Vec<u8>,
        kde: Vec<u8>,
        text: String,
    }
    struct ParsedFileClipboard {
        uris: Vec<String>,
        cut: bool,
    }
    extern "Rust" {
        type ArchiveOffer;
        fn prepare_offer(root: String, entries: Vec<String>) -> Result<Box<ArchiveOffer>>;
        fn offer_urls(offer: &ArchiveOffer) -> Vec<String>;
        fn external_member(root: String, uri: String) -> Result<String>;
        fn sweep_offers(root: String) -> Result<()>;
        fn encode_file_clipboard(uris: Vec<String>, cut: bool) -> Result<FileClipboardPayload>;
        fn decode_file_clipboard(
            uri: &[u8],
            gnome: &[u8],
            kde: &[u8],
            text: &[u8],
            present: u8,
        ) -> Result<ParsedFileClipboard>;
    }
}
fn decode_file_clipboard(
    uri: &[u8],
    gnome: &[u8],
    kde: &[u8],
    text: &[u8],
    present: u8,
) -> Result<ffi::ParsedFileClipboard, Box<dyn std::error::Error>> {
    use hics_fm_core::{ClipboardEffect, FileClipboardOffer, parse_file_clipboard};
    if present & !15 != 0 {
        return Err("invalid clipboard transport part mask".into());
    }
    let parsed = parse_file_clipboard(FileClipboardOffer {
        uri_list: (present & 1 != 0).then_some(uri),
        gnome: (present & 2 != 0).then_some(gnome),
        kde_cut: (present & 4 != 0).then_some(kde),
        text: (present & 8 != 0).then_some(text),
    })?;
    Ok(ffi::ParsedFileClipboard {
        uris: parsed.uris.into_iter().map(|uri| uri.as_str().to_owned()).collect(),
        cut: parsed.effect == ClipboardEffect::Cut,
    })
}
fn encode_file_clipboard(
    uris: Vec<String>,
    cut: bool,
) -> Result<ffi::FileClipboardPayload, Box<dyn std::error::Error>> {
    use hics_fm_core::{ClipboardEffect, FileClipboard, Uri};
    let uris = uris.into_iter().map(|uri| Uri::parse(&uri)).collect::<Result<Vec<_>, _>>()?;
    let payload = FileClipboard::from_uris(
        uris,
        if cut { ClipboardEffect::Cut } else { ClipboardEffect::Copy },
    )?
    .encode()?;
    Ok(ffi::FileClipboardPayload {
        uri_list: payload.uri_list,
        gnome: payload.gnome,
        kde: payload.kde_cut,
        text: payload.text,
    })
}

struct ArchiveOffer(hics_fm_backend_archive::drag::Export);

fn prepare_offer(
    root: String,
    entries: Vec<String>,
) -> Result<Box<ArchiveOffer>, Box<dyn std::error::Error>> {
    let context = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(1));
    Ok(Box::new(ArchiveOffer(hics_fm_backend_archive::drag::prepare(
        std::path::Path::new(&root),
        entries,
        &context,
    )?)))
}
fn offer_urls(offer: &ArchiveOffer) -> Vec<String> {
    offer.0.urls().to_vec()
}
fn sweep_offers(root: String) -> Result<(), Box<dyn std::error::Error>> {
    hics_fm_backend_archive::drag::sweep(std::path::Path::new(&root)).map_err(Into::into)
}

fn external_member(root: String, uri: String) -> Result<String, Box<dyn std::error::Error>> {
    let offer = prepare_offer(root, vec![uri])?;
    let url = offer.0.urls().first().ok_or("missing archive member")?.clone();
    offer.0.retain_until_expiry();
    Ok(url)
}
