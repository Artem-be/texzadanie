use super::{RequirementFile, TaskFile};
use serde_yaml_ng::from_str;

// @req SCS-YAML-001
// @req SCS-YAML-002
#[test]
fn yaml_requires_real_lists_and_text_titles() {
    for empty in ["", "null", "~", "{}"] {
        assert!(from_str::<RequirementFile>(&format!("requirements: {empty}")).is_err());
        assert!(from_str::<TaskFile>(&format!("tasks: {empty}")).is_err());
    }
    assert!(
        from_str::<RequirementFile>("requirements: []")
            .unwrap()
            .requirements
            .is_empty()
    );
    assert!(from_str::<TaskFile>("tasks: []").unwrap().tasks.is_empty());
    for title in ["null", "''", "42"] {
        assert!(
            from_str::<RequirementFile>(&format!("requirements: [{{id: A, title: {title}}}]"))
                .is_err()
        );
        assert!(
            from_str::<TaskFile>(&format!(
                "tasks: [{{id: T, requirementId: A, title: {title}, status: done}}]"
            ))
            .is_err()
        );
    }
}
