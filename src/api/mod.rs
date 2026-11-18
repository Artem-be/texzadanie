mod state;

use crate::{
    Annotation, Coverage, Kind, Report, Requirement, RequirementType, ScanPaths, Status, Task,
    TaskStatus, scan,
};
use axum::{
    Json, Router,
    extract::{FromRequestParts, Path, Query, State, rejection::PathRejection},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use state::{ScanJob, Service};
use std::{cmp::Ordering, sync::Arc};

type App = Arc<Service>;

pub async fn router(paths: ScanPaths) -> Result<Router, String> {
    start(Arc::new(move || scan(&paths))).await
}
async fn start(job: ScanJob) -> Result<Router, String> {
    let service = Service::start(job).await?;
    Ok(Router::new()
        .route("/healthcheck", get(health))
        .route("/stats", get(get_stats))
        .route("/requirements", get(requirements))
        .route("/requirements/{id}", get(detail))
        .route("/annotations", get(annotations))
        .route("/tasks", get(tasks))
        .route("/scan", get(scan_status).post(trigger))
        .fallback(|| async { error(StatusCode::NOT_FOUND, "not_found", "Unknown endpoint") })
        .method_not_allowed_fallback(|| async {
            error(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "Unsupported HTTP method",
            )
        })
        .with_state(service))
}

fn error(code: StatusCode, kind: &str, message: &str) -> Response {
    (code, Json(json!({"error":kind,"message":message}))).into_response()
}

struct Params<T>(T);

// @req SCS-API-010
impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S> for Params<T> {
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        Query::<T>::from_request_parts(parts, state)
            .await
            .map(|Query(q)| Self(q))
            .map_err(|e| error(StatusCode::BAD_REQUEST, "invalid_parameter", &e.body_text()))
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Sort {
    #[default]
    Id,
    UpdatedAt,
}
#[derive(Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Order {
    #[default]
    Asc,
    Desc,
}

fn compare(
    sort: &Sort,
    order: &Order,
    a: (&str, DateTime<Utc>),
    b: (&str, DateTime<Utc>),
) -> Ordering {
    let by = match sort {
        Sort::Id => a.0.cmp(b.0),
        Sort::UpdatedAt => a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)),
    };
    if *order == Order::Desc {
        by.reverse()
    } else {
        by
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequirementParams {
    #[serde(rename = "type")]
    kind: Option<RequirementType>,
    status: Option<Status>,
    #[serde(default)]
    sort: Sort,
    #[serde(default)]
    order: Order,
}
impl RequirementParams {
    fn matches(&self, kind: RequirementType, status: Status) -> bool {
        self.kind.is_none_or(|value| value == kind)
            && self.status.is_none_or(|value| value == status)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskParams {
    status: Option<TaskStatus>,
    #[serde(default)]
    orphans: bool,
    #[serde(default)]
    sort: Sort,
    #[serde(default)]
    order: Order,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnnotationParams {
    #[serde(rename = "type")]
    kind: Option<Kind>,
    #[serde(default)]
    orphans: bool,
}

#[derive(Serialize)]
struct RequirementView<'a> {
    #[serde(flatten)]
    requirement: &'a Requirement,
    status: Status,
}
impl<'a> From<&'a Coverage> for RequirementView<'a> {
    fn from(row: &'a Coverage) -> Self {
        Self {
            requirement: &row.requirement,
            status: row.status,
        }
    }
}
#[derive(Serialize)]
struct Detail<'a> {
    #[serde(flatten)]
    requirement: RequirementView<'a>,
    annotations: Vec<&'a Annotation>,
    tasks: Vec<&'a Task>,
}

// @req SCS-API-001
async fn health(State(s): State<App>, _: Params<Empty>) -> Json<Value> {
    let status = if s.degraded().await {
        "degraded"
    } else {
        "healthy"
    };
    Json(json!({"status":status,"version":env!("CARGO_PKG_VERSION"),"timestamp":Utc::now()}))
}

// @req SCS-API-002
fn stats(r: &Report, time: DateTime<Utc>) -> Value {
    let summary = &r.summary;
    let fr = r
        .requirements
        .iter()
        .filter(|x| x.requirement.kind == RequirementType::FR)
        .count();
    let implementations = r
        .annotations
        .iter()
        .filter(|a| a.kind == Kind::Impl)
        .count();
    let (mut open, mut in_progress, mut done) = (0, 0, 0);
    for t in &r.tasks {
        match t.status {
            TaskStatus::Open => open += 1usize,
            TaskStatus::InProgress => in_progress += 1usize,
            TaskStatus::Done => done += 1usize,
        }
    }
    json!({
        "requirements":{"total":summary.total,"byType":{"FR":fr,"AR":summary.total-fr},
            "byStatus":{"covered":summary.covered,"partial":summary.partial,"missing":summary.missing}},
        "annotations":{"total":r.annotations.len(),"impl":implementations,"test":r.annotations.len()-implementations,"orphans":summary.orphan_annotations},
        "tasks":{"total":r.tasks.len(),"byStatus":{"open":open,"in_progress":in_progress,"done":done},"orphans":summary.orphan_tasks},
        "coverage":summary.coverage,"lastScanAt":time
    })
}
async fn get_stats(State(s): State<App>, _: Params<Empty>) -> Response {
    Json(&s.snapshot().await.stats).into_response()
}

// @req SCS-API-003
async fn requirements(State(s): State<App>, Params(q): Params<RequirementParams>) -> Response {
    let snapshot = s.snapshot().await;
    let mut rows: Vec<_> = snapshot
        .report
        .requirements
        .iter()
        .filter(|row| q.matches(row.requirement.kind, row.status))
        .map(RequirementView::from)
        .collect();
    rows.sort_by(|a, b| {
        compare(
            &q.sort,
            &q.order,
            (&a.requirement.id, a.requirement.updated_at),
            (&b.requirement.id, b.requirement.updated_at),
        )
    });
    Json(rows).into_response()
}

// @req SCS-API-004
async fn detail(
    State(s): State<App>,
    id: Result<Path<String>, PathRejection>,
    _: Params<Empty>,
) -> Response {
    let id = match id {
        Ok(Path(id)) => id,
        Err(e) => return error(StatusCode::BAD_REQUEST, "invalid_parameter", &e.body_text()),
    };
    let snapshot = s.snapshot().await;
    let report = &snapshot.report;
    let Some(row) = report.requirements.iter().find(|r| r.requirement.id == id) else {
        return error(
            StatusCode::NOT_FOUND,
            "not_found",
            &format!("Requirement '{id}' not found"),
        );
    };
    Json(Detail {
        requirement: row.into(),
        annotations: report
            .annotations
            .iter()
            .filter(|a| a.req_id == id)
            .map(|a| &a.item)
            .collect(),
        tasks: report
            .tasks
            .iter()
            .filter(|t| t.requirement_id == id)
            .map(|t| &t.item)
            .collect(),
    })
    .into_response()
}

// @req SCS-API-005
async fn annotations(State(s): State<App>, Params(q): Params<AnnotationParams>) -> Response {
    let snapshot = s.snapshot().await;
    let rows: Vec<_> = snapshot
        .report
        .annotations
        .iter()
        .filter(|a| (!q.orphans || a.orphan) && q.kind.is_none_or(|k| a.kind == k))
        .map(|a| &a.item)
        .collect();
    Json(rows).into_response()
}

// @req SCS-API-006
async fn tasks(State(s): State<App>, Params(q): Params<TaskParams>) -> Response {
    let snapshot = s.snapshot().await;
    let mut rows: Vec<_> = snapshot
        .report
        .tasks
        .iter()
        .filter(|t| (!q.orphans || t.orphan) && q.status.is_none_or(|v| t.status == v))
        .map(|t| &t.item)
        .collect();
    rows.sort_by(|a, b| {
        compare(
            &q.sort,
            &q.order,
            (&a.id, a.updated_at),
            (&b.id, b.updated_at),
        )
    });
    Json(rows).into_response()
}

// @req SCS-API-007
async fn scan_status(State(s): State<App>, _: Params<Empty>) -> Json<state::Attempt> {
    Json(s.attempt().await)
}
async fn trigger(State(s): State<App>, _: Params<Empty>) -> impl IntoResponse {
    (StatusCode::ACCEPTED, Json(s.trigger().await))
}

#[cfg(test)]
#[path = "../../tests/unit/scan_concurrency.rs"]
mod scan_concurrency;

#[cfg(test)]
#[path = "../../tests/unit/filter_sort.rs"]
mod filter_sort;
