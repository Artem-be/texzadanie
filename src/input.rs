use crate::{Requirement, RequirementType, Task, TaskStatus};
use chrono::{DateTime, Utc};
use serde::{Deserialize, de::DeserializeOwned};
use std::{collections::HashSet, fs::File, path::Path};

#[derive(Deserialize)]
struct RequirementFile {
    #[serde(deserialize_with = "list")]
    requirements: Vec<RawRequirement>,
}
#[derive(Deserialize)]
struct TaskFile {
    #[serde(deserialize_with = "list")]
    tasks: Vec<RawTask>,
}

#[derive(Deserialize)]
struct RawRequirement {
    #[serde(deserialize_with = "nonempty_text")]
    id: String,
    #[serde(deserialize_with = "nonempty_text")]
    title: String,
    #[serde(rename = "type")]
    kind: Option<RequirementType>,
    #[serde(default)]
    description: String,
    #[serde(flatten)]
    dates: Dates,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTask {
    #[serde(deserialize_with = "nonempty_text")]
    id: String,
    #[serde(deserialize_with = "nonempty_text")]
    title: String,
    #[serde(deserialize_with = "nonempty_text")]
    requirement_id: String,
    status: TaskStatus,
    assignee: Option<String>,
    #[serde(flatten)]
    dates: Dates,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dates {
    created_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

// @req SCS-YAML-003
impl Dates {
    fn resolve(self, modified: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
        (
            self.created_at.or(self.updated_at).unwrap_or(modified),
            self.updated_at.or(self.created_at).unwrap_or(modified),
        )
    }
}

// @req SCS-ERR-001
fn read<T: DeserializeOwned>(path: &Path) -> Result<(T, DateTime<Utc>), String> {
    let io_error = |e| format!("{}: {e}", path.display());
    let file = File::open(path).map_err(io_error)?;
    let modified = file
        .metadata()
        .and_then(|m| m.modified())
        .map_err(io_error)?;
    let document = serde_yaml_ng::from_reader(file).map_err(|e| {
        let line = e.location().map(|loc| loc.line()).unwrap_or(1);
        format!("{}: line {line}: {e}", path.display())
    })?;
    Ok((document, modified.into()))
}

// @req SCS-YAML-001
// @req SCS-YAML-002
fn nonempty_text<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    match serde_yaml_ng::Value::deserialize(deserializer)? {
        serde_yaml_ng::Value::String(text) if !text.trim().is_empty() => Ok(text),
        _ => Err(serde::de::Error::custom("expected a nonempty string")),
    }
}

fn list<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    Option::<Vec<T>>::deserialize(deserializer)?.ok_or_else(|| {
        serde::de::Error::custom("expected a YAML sequence, use [] for an empty list")
    })
}

#[cfg(test)]
#[path = "../tests/unit/yaml.rs"]
mod yaml_tests;

fn check_id(path: &Path, seen: &mut HashSet<String>, id: &str) -> Result<(), String> {
    if !seen.insert(id.to_owned()) {
        return Err(format!("{}: duplicate id {id}", path.display()));
    }
    Ok(())
}

// @req SCS-YAML-001
// @req SCS-YAML-003
pub(crate) fn requirements(path: &Path) -> Result<Vec<Requirement>, String> {
    let (data, modified) = read::<RequirementFile>(path)?;
    let mut seen = HashSet::new();
    data.requirements
        .into_iter()
        .map(|r| {
            check_id(path, &mut seen, &r.id)?;
            let kind = r.kind.unwrap_or_else(|| {
                if r.id.starts_with("AR-") {
                    RequirementType::AR
                } else {
                    RequirementType::FR
                }
            });
            let (created_at, updated_at) = r.dates.resolve(modified);
            Ok(Requirement {
                id: r.id,
                title: r.title,
                description: r.description,
                kind,
                created_at,
                updated_at,
            })
        })
        .collect()
}

// @req SCS-YAML-002
// @req SCS-YAML-003
pub(crate) fn tasks(path: &Path) -> Result<Vec<Task>, String> {
    let (data, modified) = read::<TaskFile>(path)?;
    let mut seen = HashSet::new();
    data.tasks
        .into_iter()
        .map(|t| {
            check_id(path, &mut seen, &t.id)?;
            let (created_at, updated_at) = t.dates.resolve(modified);
            Ok(Task {
                id: t.id,
                title: t.title,
                requirement_id: t.requirement_id,
                status: t.status,
                assignee: t.assignee,
                created_at,
                updated_at,
            })
        })
        .collect()
}
