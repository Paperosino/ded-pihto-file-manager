//! Single-thread test scheduler. No task runs until explicitly dispatched.
use std::{collections::VecDeque, future::Future, pin::Pin, time::Duration};
use tokio::time::Instant;

pub struct ManualClock(Instant);

#[derive(Default)]
pub struct FakeSpawner(VecDeque<Pin<Box<dyn Future<Output = ()> + Send>>>);
impl ManualClock {
    pub fn new() -> Self {
        Self(Instant::now())
    }
    pub fn now(&self) -> u64 {
        Instant::now().duration_since(self.0).as_secs()
    }
    pub async fn advance(&self, seconds: u64) {
        tokio::time::advance(Duration::from_secs(seconds)).await;
    }
}
impl FakeSpawner {
    pub fn enqueue(&mut self, job: impl Future<Output = ()> + Send + 'static) {
        self.0.push_back(Box::pin(job));
    }
    pub async fn run_next(&mut self) -> bool {
        if let Some(task) = self.0.pop_front() {
            task.await;
            true
        } else {
            false
        }
    }
}
