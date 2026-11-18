use crate::scanner::ScannedFiles;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RequirementType {
    FR,
    AR,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Open,
    InProgress,
    Done,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Requirement {
    pub id: String,
    pub title: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: RequirementType,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub requirement_id: String,
    pub status: TaskStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Impl,
    Test,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    pub file: String,
    pub line: usize,
    pub req_id: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub snippet: String,
}

#[derive(Debug, Serialize)]
pub struct Linked<T> {
    #[serde(flatten)]
    pub item: T,
    pub orphan: bool,
}

impl<T> std::ops::Deref for Linked<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.item
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Covered,
    Partial,
    Missing,
}
impl Status {
    // @req SCS-COV-001
    fn from_counts(implementations: usize, tests: usize) -> Self {
        match (implementations, tests) {
            (0, _) => Self::Missing,
            (_, 0) => Self::Partial,
            _ => Self::Covered,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    #[serde(flatten)]
    pub requirement: Requirement,
    pub impl_count: usize,
    pub test_count: usize,
    pub status: Status,
}
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub total: usize,
    pub covered: usize,
    pub partial: usize,
    pub missing: usize,
    pub coverage: f64,
    pub orphan_annotations: usize,
    pub orphan_tasks: usize,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub requirements: Vec<Coverage>,
    pub annotations: Vec<Linked<Annotation>>,
    pub tasks: Vec<Linked<Task>>,
    pub summary: Summary,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}
impl Report {
    // @req SCS-COV-001
    // @req SCS-COV-002
    // @req SCS-SCAN-003
    pub(crate) fn assemble(
        requirements: Vec<Requirement>,
        tasks: Vec<Task>,
        files: ScannedFiles,
    ) -> Self {
        let mut counts: HashMap<&str, (usize, usize)> = requirements
            .iter()
            .map(|r| (r.id.as_str(), (0, 0)))
            .collect();
        let mut summary = Summary {
            total: requirements.len(),
            ..Summary::default()
        };
        let annotations = files
            .annotations
            .into_iter()
            .map(|annotation| {
                let orphan = if let Some((implementations, tests)) =
                    counts.get_mut(annotation.req_id.as_str())
                {
                    match annotation.kind {
                        Kind::Impl => *implementations += 1,
                        Kind::Test => *tests += 1,
                    }
                    false
                } else {
                    summary.orphan_annotations += 1;
                    true
                };
                Linked {
                    item: annotation,
                    orphan,
                }
            })
            .collect();
        let tasks = tasks
            .into_iter()
            .map(|task| {
                let orphan = !counts.contains_key(task.requirement_id.as_str());
                if orphan {
                    summary.orphan_tasks += 1;
                }
                Linked { item: task, orphan }
            })
            .collect();
        let totals: Vec<_> = requirements.iter().map(|r| counts[r.id.as_str()]).collect();
        let rows = requirements
            .into_iter()
            .zip(totals)
            .map(|(requirement, (impl_count, test_count))| {
                let status = Status::from_counts(impl_count, test_count);
                match status {
                    Status::Missing => summary.missing += 1,
                    Status::Partial => summary.partial += 1,
                    Status::Covered => summary.covered += 1,
                }
                Coverage {
                    requirement,
                    impl_count,
                    test_count,
                    status,
                }
            })
            .collect();
        if summary.total > 0 {
            summary.coverage = 100.0 * summary.covered as f64 / summary.total as f64;
        }
        Self {
            requirements: rows,
            annotations,
            tasks,
            summary,
            warnings: files.warnings,
            errors: files.errors,
        }
    }
    // @req SCS-CLI-001
    pub fn passes_strict(&self) -> bool {
        self.errors.is_empty()
            && self.summary.total > 0
            && self.summary.covered == self.summary.total
            && self.summary.orphan_annotations == 0
            && self.summary.orphan_tasks == 0
    }
}

#[cfg(test)]
#[path = "../tests/unit/coverage.rs"]
mod coverage_tests;
