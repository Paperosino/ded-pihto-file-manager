//! Explicit CRC32C requests from the properties dialog.
use super::*;

impl qobject::PropertiesModel {
    pub fn calculate_checksum(mut self: Pin<&mut Self>) {
        if *self.checking() {
            self.rust().checksum_token.cancel();
            self.set_checking(false);
            return;
        }
        if *self.busy() || !*self.can_checksum() || self.rust().cancellation.is_cancelled() {
            return;
        }
        let (Some(uri), Some(id), Some(runtime)) =
            (self.rust().uri.clone(), self.rust().inspected_identity, crate::runtime_handle())
        else {
            self.set_checksum(message("properties_unavailable", &[]));
            return;
        };
        let mut cx = OpContext::new(DirGeneration(self.rust().generation));
        cx.deadline = Some(Instant::now() + Duration::from_secs(600));
        let token = cx.cancellation.clone();
        self.as_mut().rust_mut().checksum_token = token.clone();
        self.as_mut().set_checksum(QString::default());
        self.as_mut().set_checking(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = crate::worker::recover_worker(
                "checksum",
                hics_fm_backend_local::checksum_crc32c(uri, id, cx),
            )
            .await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().set_checksum(match result {
                    Ok(Ok(value)) => QString::from(&format!("{value:08x}")),
                    _ => message("properties_unavailable", &[]),
                });
                model.set_checking(false);
            }));
        });
    }
}
