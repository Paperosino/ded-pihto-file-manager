Vendored from crates.io suppaftp 6.3.0, revision 96cb46417e65ccb0f9f0b7ec8613c141c151c6b5, under LICENSE-MIT.
The sync implicit TLS constructor accepts a caller-provided TcpStream so HICS can register cancellation and both timeouts before reading the greeting.
Remove the patch when the pinned Rust toolchain supports upstream connect_secure_implicit_with_stream (available in 13.1.0, Rust 1.88).
The synchronous path also omits raw command, response, user and listing traces to keep credentials and server payloads out of diagnostics. Whitespace normalized in README and a doc comment.
