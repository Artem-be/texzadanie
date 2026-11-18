use sdd_coverage::{Kind, RequirementType, ScanPaths, Status, scan};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::TempDir;

fn paths(root: &Path) -> ScanPaths {
    ScanPaths {
        requirements: root.join("requirements.yaml"),
        tasks: root.join("tasks.yaml"),
        source: root.join("src"),
        tests: root.join("tests"),
    }
}

const REQUIREMENT: &str = "requirements:\n  - {id: FR-X, title: Example}\n";
fn project() -> (TempDir, ScanPaths) {
    let temp = tempfile::tempdir().unwrap();
    let p = paths(temp.path());
    fs::create_dir(&p.source).unwrap();
    fs::create_dir(&p.tests).unwrap();
    fs::write(&p.requirements, REQUIREMENT).unwrap();
    fs::write(&p.tasks, "tasks: []").unwrap();
    (temp, p)
}
fn cli(p: &ScanPaths, strict: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sdd-coverage"));
    cmd.arg("scan")
        .arg("--requirements")
        .arg(&p.requirements)
        .arg("--source")
        .arg(&p.source)
        .arg("--tests")
        .arg(&p.tests);
    if strict {
        cmd.arg("--strict");
    }
    cmd.output().unwrap()
}
fn mark_covered(p: &ScanPaths) {
    fs::write(p.source.join("demo.rs"), "// @req FR-X\n").unwrap();
    fs::write(p.tests.join("anything.py"), "# @req FR-X\n").unwrap();
}

// @req SCS-SCAN-001
// @req SCS-SCAN-002
// @req SCS-CLI-001
#[test]
fn six_languages_and_custom_test_root_pass_cli_strict() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/mixed");
    let mut p = paths(&root);
    p.tests = root.join("checks");
    let output = cli(&p, true);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["summary"]["coverage"], 100.0);
    assert_eq!(data["tasks"][0]["status"], "done");
    let rows = data["annotations"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    for (file, line, kind) in [
        ("checks/nested/arbitrary.dart", 1, "test"),
        ("src/demo.js", 3, "impl"),
        ("src/demo_test.go", 3, "test"),
        ("src/nested/demo.rs", 1, "impl"),
        ("src/nested/demo.ts", 1, "impl"),
        ("src/test_demo.py", 4, "test"),
    ] {
        let a = rows.iter().find(|r| r["file"] == file).unwrap();
        assert_eq!(a["line"], line);
        assert_eq!(a["type"], kind);
        assert_eq!(a["reqId"], "FR-DEMO-001");
        assert!(a["snippet"].as_str().unwrap().contains("@req FR-DEMO-001"));
    }
}

// @req SCS-SCAN-002
#[test]
fn nested_test_root_wins_without_double_counting() {
    let (_dir, mut p) = project();
    p.tests = p.source.join("spec");
    fs::create_dir(&p.tests).unwrap();
    fs::write(p.tests.join("anything.rs"), "// @req FR-X").unwrap();
    fs::write(p.source.join("app.test.ts"), "// @req FR-X").unwrap();
    let report = scan(&p).unwrap();
    assert_eq!(report.annotations.len(), 2);
    assert!(report.annotations.iter().all(|a| a.kind == Kind::Test));
}

// @req SCS-COV-001
// @req SCS-COV-002
#[test]
fn coverage_uses_implementations_and_tests_per_requirement() {
    let (_dir, p) = project();
    fs::write(&p.requirements,"requirements:\n  - {id: BOTH, title: Both}\n  - {id: IMPL, title: Impl}\n  - {id: TEST, title: Test}\n  - {id: NONE, title: None}").unwrap();
    fs::write(
        p.source.join("demo.rs"),
        "// @req BOTH @req IMPL\n// @req BOTH",
    )
    .unwrap();
    fs::write(p.tests.join("demo.rs"), "// @req BOTH\n// @req TEST").unwrap();
    let report = scan(&p).unwrap();
    let rows: Vec<_> = report
        .requirements
        .iter()
        .map(|r| (r.status, r.impl_count, r.test_count))
        .collect();
    assert_eq!(
        rows,
        vec![
            (Status::Covered, 2, 1),
            (Status::Partial, 1, 0),
            (Status::Missing, 0, 1),
            (Status::Missing, 0, 0)
        ]
    );
    let s = report.summary;
    assert_eq!(
        (s.covered, s.partial, s.missing, s.total, s.coverage),
        (1, 1, 2, 4, 25.0)
    );
    assert_eq!(cli(&p, true).status.code(), Some(1));
}

// @req SCS-CLI-001
// @req SCS-COV-002
// @req SCS-ERR-002
#[test]
fn empty_project_warns_has_zero_coverage_and_fails_strict() {
    let (_dir, p) = project();
    fs::write(&p.requirements, "requirements: []").unwrap();
    let report = scan(&p).unwrap();
    assert_eq!((report.summary.total, report.summary.coverage), (0, 0.0));
    assert!(!report.warnings.is_empty());
    assert!(report.errors.is_empty());
    assert!(cli(&p, false).status.success());
    assert_eq!(cli(&p, true).status.code(), Some(1));
}

// @req SCS-SCAN-003
// @req SCS-CLI-001
#[test]
fn orphan_task_or_annotation_each_fails_strict_at_full_coverage() {
    let (_dir, p) = project();
    mark_covered(&p);
    fs::write(
        &p.tasks,
        "tasks: [{id: TASK-1, title: Orphan, requirementId: UNKNOWN, status: open}]",
    )
    .unwrap();
    let report = scan(&p).unwrap();
    assert_eq!(report.summary.coverage, 100.0);
    assert_eq!(
        (
            report.summary.orphan_tasks,
            report.summary.orphan_annotations
        ),
        (1, 0)
    );
    assert!(report.tasks[0].orphan);
    assert_eq!(cli(&p, true).status.code(), Some(1));
    fs::write(&p.tasks, "tasks: []").unwrap();
    fs::write(p.source.join("orphan.ts"), "// @req UNKNOWN").unwrap();
    let report = scan(&p).unwrap();
    assert_eq!(
        (
            report.summary.orphan_tasks,
            report.summary.orphan_annotations
        ),
        (0, 1)
    );
    assert!(
        report
            .annotations
            .iter()
            .any(|a| a.orphan && a.req_id == "UNKNOWN")
    );
    assert_eq!(cli(&p, true).status.code(), Some(1));
    assert!(cli(&p, false).status.success());
}

// @req SCS-YAML-001
// @req SCS-YAML-002
#[test]
fn rejects_empty_duplicate_ids_missing_fields_and_unknown_task_status() {
    let (_dir, p) = project();
    for yaml in [
        "requirements: [{id: ' ', title: X}]",
        "requirements: [{id: '', title: X}]",
        "requirements: [{id: null, title: X}]",
        "requirements: [{id: FR-X}]",
        "requirements: [{title: X}]",
        "requirements: [{id: X, title: A}, {id: X, title: B}]",
    ] {
        fs::write(&p.requirements, yaml).unwrap();
        assert!(scan(&p).is_err(), "{yaml}");
    }
    fs::write(&p.requirements, REQUIREMENT).unwrap();
    for (id, reference, status, duplicate) in [
        (" ", "FR-X", "open", false),
        ("T", " ", "done", false),
        ("T", "FR-X", "unknown", false),
        ("T", "FR-X", "in_progress", true),
    ] {
        let task = format!(
            "  - {{id: '{id}', requirementId: '{reference}', title: X, status: {status}}}\n"
        );
        let body = format!("tasks:\n{}", task.repeat(if duplicate { 2 } else { 1 }));
        fs::write(&p.tasks, &body).unwrap();
        assert!(scan(&p).is_err(), "{body}");
    }
}

// @req SCS-YAML-003
#[test]
fn metadata_uses_yaml_then_prefix_and_file_modification_time() {
    let (_dir, p) = project();
    fs::write(&p.requirements,"requirements:\n  - {id: AR-X, title: A}\n  - {id: OTHER, title: B}\n  - {id: FR-EXPLICIT, title: C, type: AR, createdAt: '2024-01-01T00:00:00Z', updatedAt: '2025-01-01T00:00:00Z'}").unwrap();
    fs::write(&p.tasks,"tasks: [{id: X, requirementId: OTHER, title: Test, status: in_progress, updatedAt: '2025-01-01T00:00:00Z'}, {id: Y, requirementId: AR-X, title: Test, status: done}]").unwrap();
    let r = scan(&p).unwrap();
    let a = &r.requirements[0].requirement;
    assert_eq!(a.kind, RequirementType::AR);
    let modified: chrono::DateTime<chrono::Utc> = fs::metadata(&p.requirements)
        .unwrap()
        .modified()
        .unwrap()
        .into();
    assert_eq!((a.created_at, a.updated_at), (modified, modified));
    assert_eq!(r.requirements[1].requirement.kind, RequirementType::FR);
    let c = &r.requirements[2].requirement;
    assert_eq!(c.kind, RequirementType::AR);
    assert_eq!(c.created_at.to_rfc3339(), "2024-01-01T00:00:00+00:00");
    assert_eq!(c.updated_at.to_rfc3339(), "2025-01-01T00:00:00+00:00");
    assert_eq!(
        (r.tasks[0].created_at, r.tasks[0].updated_at),
        (c.updated_at, c.updated_at)
    );
    let modified: chrono::DateTime<chrono::Utc> =
        fs::metadata(&p.tasks).unwrap().modified().unwrap().into();
    assert_eq!(
        (r.tasks[1].created_at, r.tasks[1].updated_at),
        (modified, modified)
    );
}

// @req SCS-ERR-001
#[test]
fn missing_file_names_path_and_yaml_syntax_error_names_line() {
    let (_dir, p) = project();
    fs::remove_file(&p.tasks).unwrap();
    assert!(scan(&p).unwrap_err().contains(p.tasks.to_str().unwrap()));
    fs::write(&p.tasks, "tasks:\n  - {id: ]\n").unwrap();
    let output = cli(&p, false);
    assert_eq!(output.status.code(), Some(2));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("tasks.yaml: line 2"), "{error}");
    fs::remove_file(&p.requirements).unwrap();
    assert!(
        scan(&p)
            .unwrap_err()
            .contains(p.requirements.to_str().unwrap())
    );
}

// @req SCS-ERR-002
// @req SCS-CLI-001
#[test]
fn source_read_error_preserves_other_results_and_fails_strict() {
    let (_dir, p) = project();
    mark_covered(&p);
    fs::write(p.source.join("broken.py"), [0xff]).unwrap();
    let report = scan(&p).unwrap();
    assert_eq!(report.summary.coverage, 100.0);
    assert_eq!(report.errors.len(), 1);
    assert!(report.errors[0].contains("broken.py"));
    let out = cli(&p, true);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stderr).unwrap().contains("warning:"));
}
