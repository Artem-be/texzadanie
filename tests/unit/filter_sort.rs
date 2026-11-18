use super::*;

// @req SCS-API-003
// @req SCS-API-006
#[test]
fn combined_filters_and_equal_date_sort_have_deterministic_results() {
    let filter = RequirementParams {
        kind: Some(RequirementType::AR),
        status: Some(Status::Partial),
        sort: Sort::UpdatedAt,
        order: Order::Asc,
    };
    assert!(filter.matches(RequirementType::AR, Status::Partial));
    assert!(!filter.matches(RequirementType::FR, Status::Partial));
    assert!(!filter.matches(RequirementType::AR, Status::Missing));
    let time = DateTime::UNIX_EPOCH;
    let (a, b) = (("A", time), ("B", time));
    assert_eq!(compare(&filter.sort, &filter.order, a, b), Ordering::Less);
    assert_eq!(
        compare(&Sort::UpdatedAt, &Order::Desc, a, b),
        Ordering::Greater
    );
}
