pub mod api;
mod input;
mod report;
mod scanner;

pub use report::*;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct ScanPaths {
    pub requirements: PathBuf,
    pub tasks: PathBuf,
    pub source: PathBuf,
    pub tests: PathBuf,
}

// @req SCS-YAML-001
// @req SCS-YAML-002
pub fn scan(paths: &ScanPaths) -> Result<Report, String> {
    let requirements = input::requirements(&paths.requirements)?;
    let tasks = input::tasks(&paths.tasks)?;
    let root = paths
        .requirements
        .canonicalize()
        .map_err(|e| format!("{}: {e}", paths.requirements.display()))?;
    let project = root.parent().unwrap_or(Path::new("."));
    let files = scanner::collect(project, &paths.source, &paths.tests);
    Ok(Report::assemble(requirements, tasks, files))
}
