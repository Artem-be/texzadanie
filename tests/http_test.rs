mod support;
use axum::Router;
use chrono::DateTime;
use sdd_coverage::ScanPaths;
use serde_json::{Value, json};
use std::{fs, process::Command};
use support::{call, fixture, paths, wait_phase};

async fn app() -> (tempfile::TempDir, Router) {
    let temp = tempfile::tempdir().unwrap();
    fixture(temp.path());
    let app = sdd_coverage::api::router(paths(temp.path())).await.unwrap();
    (temp, app)
}
fn values(rows: &Value, key: &str) -> Vec<String> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row[key].as_str().unwrap().to_owned())
        .collect()
}
fn timestamp(v: &Value) {
    DateTime::parse_from_rfc3339(v.as_str().unwrap()).unwrap();
}
fn finished(body: &Value) {
    timestamp(&body["startedAt"]);
    timestamp(&body["completedAt"]);
    assert!(body["duration"].is_u64());
}

// @req SCS-API-001
// @req SCS-API-002
// @req SCS-API-008
#[tokio::test]
async fn first_snapshot_has_terminal_status_health_and_exact_aggregates() {
    let (_temp, app) = app().await;
    let h = call(&app, "GET", "/healthcheck", 200).await;
    assert_eq!(h["status"], "healthy");
    assert_eq!(h["version"], env!("CARGO_PKG_VERSION"));
    timestamp(&h["timestamp"]);
    let scan = call(&app, "GET", "/scan", 200).await;
    assert_eq!(scan["status"], "completed");
    finished(&scan);
    assert_eq!(
        call(&app, "GET", "/stats", 200).await,
        json!({
            "requirements":{"total":3,"byType":{"FR":2,"AR":1},"byStatus":{"covered":1,"partial":1,"missing":1}},
            "annotations":{"total":6,"impl":3,"test":3,"orphans":2},
            "tasks":{"total":3,"byStatus":{"open":1,"in_progress":1,"done":1},"orphans":1},
            "coverage":100.0/3.0,"lastScanAt":scan["completedAt"]
        })
    );
}

// @req SCS-API-003
// @req SCS-API-004
#[tokio::test]
async fn requirements_support_both_filters_sort_keys_and_full_traceability() {
    let (_temp, app) = app().await;
    for (query, expected) in [
        ("", vec!["AR-C", "FR-A", "FR-B"]),
        ("?type=FR", vec!["FR-A", "FR-B"]),
        ("?type=FR&status=partial", vec!["FR-B"]),
        ("?type=FR&status=missing", vec![]),
        ("?status=missing", vec!["AR-C"]),
        ("?sort=id&order=desc", vec!["FR-B", "FR-A", "AR-C"]),
        ("?sort=updatedAt&order=asc", vec!["FR-B", "FR-A", "AR-C"]),
        ("?sort=updatedAt&order=desc", vec!["AR-C", "FR-A", "FR-B"]),
    ] {
        let rows = call(&app, "GET", &format!("/requirements{query}"), 200).await;
        assert_eq!(values(&rows, "id"), expected, "{query}");
    }
    let rows = call(&app, "GET", "/requirements?status=covered", 200).await;
    assert_eq!(
        rows,
        json!([{"id":"FR-A","type":"FR","title":"A","description":"alpha","status":"covered",
        "createdAt":"2022-01-01T00:00:00Z","updatedAt":"2022-01-01T00:00:00Z"}])
    );
    let mut detail = call(&app, "GET", "/requirements/FR-A", 200).await;
    let fields = detail.as_object_mut().unwrap();
    let annotations = fields.remove("annotations").unwrap();
    assert_eq!(values(&annotations, "reqId"), ["FR-A", "FR-A"]);
    assert_eq!(values(&annotations, "type"), ["impl", "test"]);
    let tasks = fields.remove("tasks").unwrap();
    let mut ids = values(&tasks, "id");
    ids.sort();
    assert_eq!(ids, ["T1", "T2"]);
    assert_eq!(detail, rows[0]);
    let err = call(&app, "GET", "/requirements/GONE", 404).await;
    assert_eq!(err["error"], "not_found");
    assert!(err["message"].as_str().unwrap().contains("GONE"));
}

// @req SCS-API-005
// @req SCS-API-006
#[tokio::test]
async fn artifact_lists_match_fields_filters_and_order() {
    let (_temp, app) = app().await;
    let all = call(&app, "GET", "/annotations?orphans=false", 200).await;
    assert_eq!(
        values(&all, "file"),
        [
            "src/z.py",
            "src/z.py",
            "src/z.py",
            "tests/a.rs",
            "tests/a.rs",
            "tests/a.rs"
        ]
    );
    assert_eq!(
        all.as_array()
            .unwrap()
            .iter()
            .map(|a| a["line"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 3, 1, 2, 3]
    );
    assert_eq!(
        values(
            &call(&app, "GET", "/annotations?type=impl", 200).await,
            "reqId"
        ),
        ["FR-A", "FR-B", "GONE"]
    );
    let rows = call(&app, "GET", "/annotations?type=test&orphans=true", 200).await;
    assert_eq!(
        rows,
        json!([{"type":"test","reqId":"GONE","file":"tests/a.rs","line":3,"snippet":"// @req FR-A\n// @req GONE"}])
    );
    for (query, expected) in [
        ("", vec!["T1", "T2", "T3"]),
        ("?sort=id&order=desc", vec!["T3", "T2", "T1"]),
        ("?sort=updatedAt", vec!["T3", "T2", "T1"]),
        ("?sort=updatedAt&order=desc", vec!["T1", "T2", "T3"]),
        ("?status=open&orphans=true", vec!["T3"]),
        ("?status=done&orphans=true", vec![]),
        ("?status=in_progress", vec!["T1"]),
    ] {
        let rows = call(&app, "GET", &format!("/tasks{query}"), 200).await;
        assert_eq!(values(&rows, "id"), expected, "{query}");
    }
    assert_eq!(
        call(&app, "GET", "/tasks?status=done", 200).await,
        json!([{"id":"T2","requirementId":"FR-A","title":"Verify","status":"done",
        "assignee":"sam","createdAt":"2022-01-01T00:00:00Z","updatedAt":"2022-01-01T00:00:00Z"}])
    );
    assert!(
        call(&app, "GET", "/tasks", 200).await[0]
            .get("assignee")
            .is_none()
    );
}

// @req SCS-API-010
#[tokio::test]
async fn invalid_parameters_are_json_errors_and_do_not_start_a_scan() {
    let (_temp, app) = app().await;
    let before = call(&app, "GET", "/scan", 200).await;
    for (method, url) in [
        ("GET", "/requirements?type=XX"),
        ("GET", "/requirements?status="),
        ("GET", "/requirements?sort=title"),
        ("GET", "/tasks?order=down"),
        ("GET", "/tasks?status=x"),
        ("GET", "/annotations?orphans=1"),
        ("GET", "/annotations?type=impl&type=test"),
        ("GET", "/stats?limit=1"),
        ("POST", "/scan?retry=true"),
    ] {
        let e = call(&app, method, url, 400).await;
        assert_eq!(e["error"], "invalid_parameter");
        assert!(!e["message"].as_str().unwrap().is_empty());
    }
    assert_eq!(call(&app, "GET", "/scan", 200).await, before);
    assert_eq!(
        call(&app, "GET", "/projects", 404).await["error"],
        "not_found"
    );
    assert_eq!(
        call(&app, "POST", "/tasks", 405).await["error"],
        "method_not_allowed"
    );
}

// @req SCS-API-008
#[test]
fn invalid_startup_exits_with_path_before_listening() {
    let t = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_sdd-coverage"))
        .current_dir(t.path())
        .args(["serve", "--bind", "127.0.0.1:0"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let e = String::from_utf8(out.stderr).unwrap();
    assert!(e.contains("requirements.yaml"));
    assert!(!e.contains("Listening on"));
}

// @req SCS-API-007
// @req SCS-API-009
#[tokio::test]
async fn failed_scans_preserve_data_and_subsequent_success_replaces_every_list() {
    let (temp, app) = app().await;
    let urls = [
        "/stats",
        "/requirements",
        "/requirements/FR-A",
        "/annotations",
        "/tasks",
    ];
    let mut original = Vec::new();
    for url in urls {
        original.push(call(&app, "GET", url, 200).await);
    }
    let p = paths(temp.path());
    let valid = fs::read(&p.tasks).unwrap();
    fs::write(&p.tasks, "tasks: [").unwrap();
    for _ in 0..2 {
        let accepted = call(&app, "POST", "/scan", 202).await;
        assert_eq!(accepted["status"], "scanning");
        timestamp(&accepted["startedAt"]);
        let failed = wait_phase(&app, "failed").await;
        finished(&failed);
        assert_eq!(failed["startedAt"], accepted["startedAt"]);
        assert_eq!(
            call(&app, "GET", "/healthcheck", 200).await["status"],
            "degraded"
        );
        for (url, old) in urls.iter().zip(&original) {
            assert_eq!(call(&app, "GET", url, 200).await, *old);
        }
        fs::write(&p.tasks, &valid).unwrap();
        fs::write(p.source.join("broken.py"), [255]).unwrap();
    }
    fs::remove_file(p.source.join("broken.py")).unwrap();
    fs::remove_file(p.source.join("z.py")).unwrap();
    fs::remove_file(p.tests.join("a.rs")).unwrap();
    fs::write(&p.requirements, "requirements: []").unwrap();
    fs::write(&p.tasks, "tasks: []").unwrap();
    let accepted = call(&app, "POST", "/scan", 202).await;
    let done = wait_phase(&app, "completed").await;
    finished(&done);
    assert_eq!(done["startedAt"], accepted["startedAt"]);
    assert_eq!(
        call(&app, "GET", "/healthcheck", 200).await["status"],
        "healthy"
    );
    let stats = call(&app, "GET", "/stats", 200).await;
    assert_eq!(stats["coverage"], 0.0);
    assert_eq!(stats["requirements"]["total"], 0);
    assert_eq!(stats["lastScanAt"], done["completedAt"]);
    assert_ne!(stats["lastScanAt"], original[0]["lastScanAt"]);
    for url in ["/requirements", "/annotations", "/tasks"] {
        assert_eq!(call(&app, "GET", url, 200).await, json!([]));
    }
    call(&app, "GET", "/requirements/FR-A", 404).await;
}

// @req SCS-SELF-001
#[test]
fn repository_itself_passes_strict_with_implementation_and_test_evidence() {
    let out = Command::new(env!("CARGO_BIN_EXE_sdd-coverage"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "scan",
            "--requirements",
            "requirements.yaml",
            "--source",
            "./src",
            "--tests",
            "./tests",
            "--strict",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let r: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["summary"]["coverage"], 100.0);
    assert_eq!(r["errors"], json!([]));
    let requirements = r["requirements"].as_array().unwrap();
    assert!(!requirements.is_empty());
    for req in requirements {
        assert_eq!(req["status"], "covered", "{}", req["id"]);
        for (kind, prefix) in [("impl", "src/"), ("test", "tests/")] {
            assert!(
                r["annotations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|a| a["type"] == kind
                        && a["reqId"] == req["id"]
                        && a["file"].as_str().unwrap().starts_with(prefix)),
                "{} lacks {kind}",
                req["id"]
            );
        }
    }
}
