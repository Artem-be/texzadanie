use super::ScanPaths;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use serde_json::Value;
use std::{fs, path::Path, time::Duration};
use tower::ServiceExt;

pub fn paths(root: &Path) -> ScanPaths {
    ScanPaths {
        requirements: root.join("requirements.yaml"),
        tasks: root.join("tasks.yaml"),
        source: root.join("src"),
        tests: root.join("tests"),
    }
}
pub fn fixture(root: &Path) {
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join("tests")).unwrap();
    fs::write(
        root.join("requirements.yaml"),
        r#"requirements:
  - {id: FR-B, title: B, description: beta, updatedAt: '2021-01-01T00:00:00Z'}
  - {id: AR-C, title: C, description: gamma, updatedAt: '2023-01-01T00:00:00Z'}
  - {id: FR-A, title: A, description: alpha, updatedAt: '2022-01-01T00:00:00Z'}
"#,
    )
    .unwrap();
    fs::write(root.join("tasks.yaml"),r#"tasks:
  - {id: T3, title: Ghost, requirementId: GONE, status: open, updatedAt: '2021-01-01T00:00:00Z'}
  - {id: T2, title: Verify, requirementId: FR-A, status: done, assignee: sam, updatedAt: '2022-01-01T00:00:00Z'}
  - {id: T1, title: Plan, requirementId: FR-A, status: in_progress, updatedAt: '2023-01-01T00:00:00Z'}
"#).unwrap();
    fs::write(
        root.join("src/z.py"),
        "# @req FR-A\n# @req FR-B\n# @req GONE\n",
    )
    .unwrap();
    fs::write(
        root.join("tests/a.rs"),
        "// @req AR-C\n// @req FR-A\n// @req GONE\n",
    )
    .unwrap();
}
pub async fn call(app: &Router, method: &str, uri: &str, code: u16) -> Value {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = tokio::time::timeout(Duration::from_secs(4), app.clone().oneshot(request))
        .await
        .expect("HTTP handler blocked")
        .unwrap();
    assert_eq!(response.status().as_u16(), code, "{method} {uri}");
    assert_eq!(response.headers()["content-type"], "application/json");
    let bytes = to_bytes(response.into_body(), 2_000_000).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}
pub async fn wait_phase(app: &Router, phase: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let body = call(app, "GET", "/scan", 200).await;
            if body["status"] == phase {
                return body;
            }
            assert_eq!(body["status"], "scanning", "{body}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("scan did not finish")
}
