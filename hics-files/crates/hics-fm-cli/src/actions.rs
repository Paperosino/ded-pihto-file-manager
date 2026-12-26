//! actions module for src.
use crate::{Uri, Usage};
use hics_fm_api::unstable::actions::Catalog;
use std::{
    error::Error,
    ffi::OsString,
    io::{self, Write},
};

pub(super) fn run(
    factory: crate::RuntimeFactory,
    args: impl Iterator<Item = OsString>,
) -> Result<(), Box<dyn Error>> {
    let args = args
        .map(|s| s.into_string().map_err(|_| Usage("use percent-encoded URIs")))
        .collect::<Result<Vec<_>, _>>()?;
    let [mode, raw, mime, extra @ ..] = args.as_slice() else {
        return Err(Usage("actions list|run URI MIME").into());
    };
    let uri = Uri::parse(raw)?;
    let rt = factory(crate::RuntimeMode::Local)?;
    let catalog = rt.block_on(Catalog::discover())?;
    for issue in catalog.rejected() {
        writeln!(io::stderr().lock(), "plugin: {issue}")?;
    }
    let result = match (mode.as_str(), extra) {
        ("list", []) => {
            serde_json::json!({"actions":catalog.matching(&uri,mime),"rejected":catalog.rejected(),"enabled":false})
        },
        ("run", [flag, plugin, action, grants @ ..])
            if flag == "--enable-once" && !grants.is_empty() =>
        {
            let bytes = rt.block_on(catalog.invoke_once(plugin, action, &uri, mime, grants))?;
            serde_json::json!({"text":std::str::from_utf8(&bytes).ok(),"bytes":bytes})
        },
        _ => {
            return Err(Usage(
                "actions list URI MIME | actions run URI MIME --enable-once PLUGIN ACTION GRANT...",
            )
            .into());
        },
    };
    writeln!(io::stdout().lock(), "{result}")?;
    Ok(())
}
