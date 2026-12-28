//! Run the ordinary copy engine behind a cancellable, supervised process.
//! The child cannot create a direct file or publish a stage without a reply.
mod wire;
use super::{mkdir, open, stat_wire::Wire};
use crate::copy::Checkpoint;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, CopyProgress, CopyReceipt, CopyStage, OpContext, VfsError};
use std::{
    fs::File,
    io::{self, Write},
    os::unix::net::UnixDatagram,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) const FLAG: &str = "--hics-mounted-copy";
pub(super) const LIMIT: usize = 512;
const IDLE: Duration = Duration::from_secs(10);
const STEP: u8 = 1;
const DIRECT: u8 = 2;
const START: u8 = 3;
const PUBLISH: u8 = 4;
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn signal(peer: &UnixDatagram, event: u8, progress: &CopyProgress) -> io::Result<()> {
    let snap = progress.snapshot();
    let mut packet = vec![event];
    snap.total_bytes.put(&mut packet)?;
    snap.logical_bytes.put(&mut packet)?;
    snap.data_bytes.put(&mut packet)?;
    packet.push(u8::from(snap.stage == CopyStage::Finalizing));
    if peer.send(&packet)? != packet.len() {
        return Err(invalid());
    }
    let mut reply = [0; 2];
    if peer.recv(&mut reply)? != 1 || reply[0] != event {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn serve(input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    let read = || Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid());
    let from = read()?;
    let to = read()?;
    let mut bytes = vec![0; 128];
    open::receive_packet(input, &mut bytes)?;
    let (options, direct, portal) = wire::options(&bytes)?;
    let mut cx = OpContext::new(DirGeneration(0));
    if portal {
        let file = File::from(super::receive_descriptor(input)?);
        cx.portal_sources = Some(Arc::new(std::collections::HashMap::from([(from.clone(), file)])));
    }
    super::reclaim::install(input)?;
    let progress = Arc::new(CopyProgress::default());
    cx.copy_progress = Some(progress.clone());
    cx.direct_copy_confirmed = direct;
    let peer = UnixDatagram::from(rustix::io::dup(input)?);
    let mut last = Instant::now();
    let mut visible = false;
    let result = crate::copy::copy_inner(&from, &to, options, None, &cx, |point| {
        let event = match point {
            Checkpoint::BeforeDirect => {
                visible = true;
                DIRECT
            },
            Checkpoint::BeforePublish if !visible => PUBLISH,
            Checkpoint::StageOpened => START,
            Checkpoint::Published | Checkpoint::SourceRevalidated => return,
            Checkpoint::Chunk(_) if last.elapsed() < Duration::from_millis(50) => return,
            _ => STEP,
        };
        if signal(&peer, event, &progress).is_err() {
            cx.cancellation.cancel();
        }
        last = Instant::now();
    });
    let packet = wire::encode(&from, result)?;
    if packet.len() > LIMIT + 4 {
        return Err(invalid());
    }
    out.write_all(&packet)?;
    out.flush()
}

#[derive(Default)]
struct State {
    permission: Option<bool>,
    total: Option<u64>,
    covered: u64,
    transferred: u64,
}
impl State {
    fn observe(&mut self, mut packet: &[u8], to: &Uri, cx: &OpContext) -> io::Result<u8> {
        let event = u8::get(&mut packet)?;
        let total = Option::<u64>::get(&mut packet)?;
        let covered = u64::get(&mut packet)?;
        let data = Option::<u64>::get(&mut packet)?;
        let [finalizing @ 0..=1] = packet else { return Err(invalid()) };
        match event {
            DIRECT
                if cx.direct_copy_confirmed
                    && self.total.is_none()
                    && self.permission.is_none() => {},
            START if self.total.is_none() && total.is_some() => self.total = total,
            PUBLISH if self.total.is_some() && self.permission.is_none() && *finalizing == 1 => {},
            STEP => {},
            _ => return Err(invalid()),
        }
        let delta = covered.checked_sub(self.covered).ok_or_else(invalid)?;
        let written =
            data.unwrap_or(self.transferred).checked_sub(self.transferred).ok_or_else(invalid)?;
        if total != self.total || covered > total.unwrap_or_default() || written > delta {
            return Err(invalid());
        }
        self.covered = covered;
        self.transferred += written;
        if let (Some(p), Some(n)) = (&cx.copy_progress, total) {
            if event == START {
                p.begin(n);
                if self.permission == Some(true) {
                    p.direct_publication(to);
                }
            }
            if data.is_some() {
                p.advance_extent(covered, written);
            } else {
                p.advance_to(covered);
            }
            if *finalizing == 1 {
                p.finalizing();
            }
        }
        Ok(event)
    }
}

pub(crate) async fn copy(
    from: Uri,
    to: Uri,
    options: CopyFileOptions,
    cx: OpContext,
) -> Result<CopyReceipt, VfsError> {
    cx.copy_step().await?;
    let limit = || {
        let idle = Instant::now() + IDLE;
        tokio::time::sleep_until(cx.deadline.map_or(idle, |d| d.min(idle)).into())
    };
    let permit = tokio::select! {
        biased;
        ()=cx.cancellation.cancelled()=>return Err(VfsError::Cancelled),
        ()=limit()=>return Err(VfsError::Timeout),
        slot=super::CHILDREN.acquire()=>slot.map_err(|e|VfsError::worker_failure("mounted.copy.admit",e))?,
    };
    let map = |e| VfsError::from_io(e, &from);
    if to.local_bytes().len() >= 4096 {
        return Err(VfsError::from_io(io::Error::from_raw_os_error(libc::ENAMETOOLONG), &to));
    }
    let (parent, child) = open::channel(from.local_bytes()).map_err(map)?;
    let policy = wire::policy(options, cx.direct_copy_confirmed, cx.portal_sources.is_some())
        .map_err(map)?;
    for bytes in [to.local_bytes(), policy.as_slice()] {
        if parent.send(bytes).map_err(map)? != bytes.len() {
            return Err(map(invalid()));
        }
    }
    if let Some(grants) = &cx.portal_sources {
        let file =
            grants.get(&from).ok_or_else(|| VfsError::SourceChanged { uri: from.clone() })?;
        super::send_descriptor(&parent, file).map_err(map)?;
    }
    let recovery = super::reclaim::channel(&parent).map_err(map)?;
    let peer = tokio::net::UnixDatagram::from_std(parent).map_err(map)?;
    let child = super::launch_with(
        permit,
        FLAG,
        0,
        LIMIT,
        move || Ok(child),
        |pipe| super::receive(pipe, LIMIT),
        Some(recovery),
    );
    tokio::pin!(child);
    let mut state = State::default();
    let mut packet = [0; 40];
    loop {
        let stop = |e| if state.permission.is_some() { mkdir::uncertain(&to) } else { e };
        let count = tokio::select! {
            biased;
            result=&mut child=>{
                let reply=result.map_err(|_|mkdir::uncertain(&to))?;
                return wire::decode(&reply,from,to,options,state.permission)
            },
            ()=cx.cancellation.cancelled()=>return Err(stop(VfsError::Cancelled)),
            ()=limit()=>return Err(stop(VfsError::Timeout)),
            result=peer.recv(&mut packet)=>result.map_err(|_|mkdir::uncertain(&to))?,
        };
        let event = state
            .observe(packet.get(..count).ok_or_else(|| map(invalid()))?, &to, &cx)
            .map_err(|_| mkdir::uncertain(&to))?;
        if let Err(error) = cx.copy_step().await {
            // Let the engine drop any unpublished named stage before forced termination.
            let _abort = peer.try_send(&[0]);
            let _cleanup = tokio::time::timeout(Duration::from_millis(100), &mut child).await;
            return Err(if state.permission.is_some() { mkdir::uncertain(&to) } else { error });
        }
        if peer.try_send(&[event]).map_err(|_| mkdir::uncertain(&to))? != 1 {
            return Err(mkdir::uncertain(&to));
        }
        if matches!(event, DIRECT | PUBLISH) {
            state.permission = Some(event == DIRECT);
        }
    }
}
