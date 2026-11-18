use super::stats;
use crate::Report;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use std::{sync::Arc, time::Instant};
use tokio::sync::Mutex;

pub(super) type ScanJob = Arc<dyn Fn() -> Result<Report, String> + Send + Sync>;
pub(super) struct Snapshot {
    pub report: Report,
    pub stats: Value,
}
pub(super) struct Service {
    job: ScanJob,
    current: Mutex<Current>,
}
struct Current {
    snapshot: Arc<Snapshot>,
    attempt: Attempt,
    degraded: bool,
}
#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Scanning,
    Completed,
    Failed,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Attempt {
    status: Phase,
    started_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    completed_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration: Option<u64>,
}
impl Attempt {
    fn start() -> Self {
        Self {
            status: Phase::Scanning,
            started_at: Utc::now(),
            completed_at: None,
            duration: None,
        }
    }
    fn finish(&mut self, phase: Phase, end: DateTime<Utc>, clock: Instant) {
        self.status = phase;
        self.completed_at = Some(end);
        self.duration = Some(clock.elapsed().as_millis() as u64);
    }
}

async fn collect(job: ScanJob) -> Result<(Arc<Snapshot>, DateTime<Utc>), String> {
    tokio::task::spawn_blocking(move || {
        let report = job()?;
        for w in &report.warnings {
            eprintln!("warning: {w}");
        }
        if !report.errors.is_empty() {
            return Err(report.errors.join("\n"));
        }
        let completed_at = Utc::now();
        let stats = stats(&report, completed_at);
        Ok((Arc::new(Snapshot { report, stats }), completed_at))
    })
    .await
    .map_err(|e| format!("scan worker: {e}"))?
}

impl Service {
    // @req SCS-API-008
    pub(super) async fn start(job: ScanJob) -> Result<Arc<Self>, String> {
        let mut attempt = Attempt::start();
        let clock = Instant::now();
        let (snapshot, end) = collect(job.clone()).await?;
        attempt.finish(Phase::Completed, end, clock);
        Ok(Arc::new(Self {
            job,
            current: Mutex::new(Current {
                snapshot,
                attempt,
                degraded: false,
            }),
        }))
    }
    pub(super) async fn snapshot(&self) -> Arc<Snapshot> {
        self.current.lock().await.snapshot.clone()
    }
    pub(super) async fn degraded(&self) -> bool {
        self.current.lock().await.degraded
    }
    pub(super) async fn attempt(&self) -> Attempt {
        self.current.lock().await.attempt.clone()
    }

    // @req SCS-API-007
    // @req SCS-API-009
    pub(super) async fn trigger(self: &Arc<Self>) -> Attempt {
        let mut current = self.current.lock().await;
        if current.attempt.status == Phase::Scanning {
            return current.attempt.clone();
        }
        let attempt = Attempt::start();
        current.attempt = attempt.clone();
        let clock = Instant::now();
        let service = self.clone();
        tokio::spawn(async move {
            let result = collect(service.job.clone()).await;
            let mut current = service.current.lock().await;
            match result {
                Ok((snapshot, end)) => {
                    let previous = std::mem::replace(&mut current.snapshot, snapshot);
                    current.attempt.finish(Phase::Completed, end, clock);
                    current.degraded = false;
                    drop(current);
                    drop(previous);
                }
                Err(error) => {
                    current.attempt.finish(Phase::Failed, Utc::now(), clock);
                    current.degraded = true;
                    drop(current);
                    eprintln!("scan failed: {error}");
                }
            }
        });
        attempt
    }
}
