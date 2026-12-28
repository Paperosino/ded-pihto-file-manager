Vendored from crates.io suppaftp 6.3.0, revision 96cb46417e65ccb0f9f0b7ec8613c141c151c6b5, under LICENSE-MIT.
Both upstream license texts (LICENSE-MIT and LICENSE-APACHE) are kept from the
same commit even though HICS redistributes the crate under the MIT option.
The sync implicit TLS constructor accepts a caller-provided TcpStream so HICS can register cancellation and both timeouts before reading the greeting.
Remove the patch when the pinned Rust toolchain supports upstream connect_secure_implicit_with_stream (available in 13.1.0, Rust 1.88).
The synchronous path also omits raw command, response, user and listing traces to keep credentials and server payloads out of diagnostics. Whitespace normalized in README and a doc comment.

Local hardening for RUSTSEC-2026-0271 (suppaftp 6.3.0). Both control
writers validate the formatted command before writing. A single terminal
CRLF is required and embedded CR or LF returns InvalidInput. No check is
applied to the binary data stream. The workspace uses the sync writer;
hics-fm-storage/tests/ftp_control.rs checks the bytes on a loopback socket.
Retain the advisory finding pending upstream migration and verification.
