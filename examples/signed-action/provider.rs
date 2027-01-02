//! ABI 1 provides read-only declarations. The application does not dlopen the library.
const DATA: &[u8] = include_bytes!("actions.toml");

#[unsafe(no_mangle)]
#[unsafe(link_section = ".hics.actions")]
pub static HICS_ACTIONS_V1: [u8; DATA.len()] = *include_bytes!("actions.toml");
