use git_compose_domain::policy::SyncPolicy;

#[test]
fn no_label_means_automatic() {
    assert_eq!(SyncPolicy::from_values([]), SyncPolicy::Automatic);
}

#[test]
fn manual_in_any_service_holds_the_whole_project() {
    assert_eq!(SyncPolicy::from_values(["manual"]), SyncPolicy::Manual);
    assert_eq!(
        SyncPolicy::from_values(["automatic", "Manual"]),
        SyncPolicy::Manual
    );
}

#[test]
fn automatic_is_spelled_out_or_left_out() {
    assert_eq!(
        SyncPolicy::from_values(["automatic", " AUTOMATIC "]),
        SyncPolicy::Automatic
    );
}

#[test]
fn a_value_not_understood_holds_the_service_back() {
    assert_eq!(SyncPolicy::from_values(["manul"]), SyncPolicy::Manual);
    assert_eq!(SyncPolicy::from_values([""]), SyncPolicy::Manual);
}
