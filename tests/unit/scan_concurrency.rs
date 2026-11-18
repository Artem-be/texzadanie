use super::start;
use crate::{ScanPaths, scan};
#[path = "../support/mod.rs"]
mod support;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};
use support::{call, fixture, paths, wait_phase};

// @req SCS-API-007
// @req SCS-API-009
#[tokio::test]
async fn overlapping_posts_share_one_scan_and_readers_keep_the_previous_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    fixture(temp.path());
    let project = paths(temp.path());
    let runs = Arc::new(AtomicUsize::new(0));
    let observed = runs.clone();
    let (release, gate) = mpsc::channel();
    let gate = Mutex::new(gate);
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let entered = Mutex::new(Some(entered));
    let app = start(Arc::new(move || {
        if observed.fetch_add(1, Ordering::SeqCst) == 1 {
            entered.lock().unwrap().take().unwrap().send(()).unwrap();
            gate.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(8))
                .map_err(|e| e.to_string())?;
        }
        scan(&project)
    }))
    .await
    .unwrap();
    let previous = call(&app, "GET", "/stats", 200).await;
    std::fs::write(temp.path().join("tasks.yaml"), "tasks: []").unwrap();
    let first = call(&app, "POST", "/scan", 202).await;
    tokio::time::timeout(Duration::from_secs(3), waiting)
        .await
        .unwrap()
        .unwrap();
    let (second, third, status, old) = tokio::join!(
        call(&app, "POST", "/scan", 202),
        call(&app, "POST", "/scan", 202),
        call(&app, "GET", "/scan", 200),
        call(&app, "GET", "/stats", 200)
    );
    assert_eq!(first["status"], "scanning");
    assert_eq!(second, first);
    assert_eq!(third, first);
    assert_eq!(status, first);
    assert_eq!(old, previous);
    assert_eq!(
        call(&app, "GET", "/tasks", 200)
            .await
            .as_array()
            .unwrap()
            .len(),
        3
    );
    release.send(()).unwrap();
    let done = wait_phase(&app, "completed").await;
    assert_eq!(done["startedAt"], first["startedAt"]);
    assert_eq!(call(&app, "GET", "/stats", 200).await["tasks"]["total"], 0);
    assert_eq!(
        runs.load(Ordering::SeqCst),
        2,
        "startup plus exactly one refresh"
    );
}
