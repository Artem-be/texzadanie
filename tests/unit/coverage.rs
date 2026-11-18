use super::Status;

// @req SCS-COV-001
#[test]
fn repeated_annotations_of_one_kind_cannot_complete_coverage() {
    for (implementations, tests, expected) in [
        (0, 0, Status::Missing),
        (0, 5, Status::Missing),
        (3, 0, Status::Partial),
        (1, 1, Status::Covered),
        (3, 4, Status::Covered),
    ] {
        assert_eq!(Status::from_counts(implementations, tests), expected);
    }
}
