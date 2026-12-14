use std::time::{Duration, Instant};

// TCP handshake elapsed time approximates one RTT. Resolve DNS before
// starting the clock and discard failed attempts from the sample.
#[derive(Clone, Copy, Default)]
pub(super) struct Link(bool);
impl Link {
    pub(super) fn measured(elapsed: Duration) -> Self {
        Self(elapsed > Duration::from_millis(300))
    }
    pub(super) fn chunk(self, normal: usize) -> usize {
        if self.0 { normal.min(16384) } else { normal }
    }
    pub(super) fn window(self, normal: usize) -> usize {
        if self.0 { 1 } else { normal }
    }
    pub(super) fn seconds(self, normal: u64) -> u64 {
        if self.0 { 2 * normal } else { normal }
    }
}
pub(super) async fn dial(
    addr: std::net::SocketAddr,
) -> std::io::Result<(tokio::net::TcpStream, Link)> {
    let start = Instant::now();
    let socket = tokio::net::TcpStream::connect(addr).await?;
    Ok((socket, Link::measured(start.elapsed())))
}
