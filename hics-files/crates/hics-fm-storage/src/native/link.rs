//! link module for native.
use std::time::{Duration, Instant};

// TCP handshake elapsed time approximates one RTT. Resolve DNS before
// starting the clock and discard failed attempts from the sample.
#[derive(Clone, Copy, Default)]
pub(super) struct Link(Duration);
impl Link {
    pub(super) fn measured(elapsed: Duration) -> Self {
        Self(elapsed)
    }
    // The HTTP libraries own the socket. Use the first cold response as
    // a conservative estimate (TCP, TLS 1.3, request), without a second
    // connection, DNS bypass or exposing credentials to a latency probe.
    pub(super) fn cold_http(elapsed: Duration) -> Self {
        Self::measured(elapsed / 3)
    }
    pub(super) fn slow(self) -> bool {
        self.0 > Duration::from_millis(300)
    }
    #[cfg(feature = "native-sftp")]
    pub(super) fn wide(self) -> bool {
        self.0 >= Duration::from_millis(25) && !self.slow()
    }
    pub(super) fn chunk(self, normal: usize) -> usize {
        if self.slow() { normal.min(16384) } else { normal }
    }
    pub(super) fn window(self, normal: usize) -> usize {
        if self.slow() { 1 } else { normal }
    }
    pub(super) fn seconds(self, normal: u64) -> u64 {
        if self.slow() { 2 * normal } else { normal }
    }
}
/// # Errors: returns an error when the operation fails.
pub(super) async fn dial(
    addr: std::net::SocketAddr,
) -> std::io::Result<(tokio::net::TcpStream, Link)> {
    let start = Instant::now();
    let socket = tokio::net::TcpStream::connect(addr).await?;
    Ok((socket, Link::measured(start.elapsed())))
}
