//! Debug-only fixture. Socket peers stay open throughout the actual Qt smoke session.
use std::{
    io::{self, Read},
    os::unix::net::UnixStream,
    sync::mpsc,
    time::Duration,
};
use tokio::task::JoinHandle;

/// Eight reads, a queued sentinel and both native connection permits.
pub struct NetworkPressure {
    peers: Vec<UnixStream>,
    tasks: Vec<JoinHandle<bool>>,
    _permits: tokio::sync::SemaphorePermit<'static>,
}

impl NetworkPressure {
    /// Called only before constructing Qt, with an explicit smoke request.
    pub fn start(host: &tokio::runtime::Runtime) -> io::Result<Self> {
        let runtime = crate::network_runtime::handle()
            .ok_or_else(|| io::Error::other("missing network runtime"))?;
        let permits = crate::storage::SLOTS.try_acquire_many(2).map_err(io::Error::other)?;
        let mut peers = Vec::new();
        let mut tasks = Vec::new();
        let (ready, started) = mpsc::channel();
        for _ in 0..8 {
            let (mut socket, peer) = UnixStream::pair()?;
            peers.push(peer);
            let tx = ready.clone();
            tasks.push(runtime.spawn_blocking(move || {
                tx.send(()).is_ok() && matches!(socket.read(&mut [0]), Ok(0))
            }));
        }
        drop(ready);
        for _ in 0..8 {
            started.recv_timeout(Duration::from_secs(3)).map_err(io::Error::other)?;
        }
        // Route the ninth task through the same entry as a mounted listing.
        let _entered = host.enter();
        tasks.push(crate::network_runtime::listing(true, || tokio::task::spawn_blocking(|| true)));
        Ok(Self { peers, tasks, _permits: permits })
    }

    /// Check that the entire workload was still pending before releasing the reads.
    pub fn finish(self, host: &tokio::runtime::Runtime) -> io::Result<()> {
        let pending = self.tasks.iter().all(|job| !job.is_finished());
        drop(self.peers);
        host.block_on(async {
            tokio::time::timeout(Duration::from_secs(2), async {
                for task in self.tasks {
                    if !task.await.map_err(io::Error::other)? {
                        return Err(io::Error::other("unexpected socket result"));
                    }
                }
                Ok(())
            })
            .await
            .map_err(io::Error::other)?
        })?;
        if !pending {
            return Err(io::Error::other("network saturation lost"));
        }
        tracing::warn!(target: "hics_files", component = "network_pressure", "PASS network saturation: 8 reads, queued sentinel, 2 connection permits, drained");
        Ok(())
    }
}
