use git_compose_domain::order::{deploy_order, split_command};

fn order(services: &[(&str, &[&str])]) -> Vec<String> {
    let after: Vec<(&str, Vec<String>)> = services
        .iter()
        .map(|(name, after)| (*name, after.iter().map(|s| s.to_string()).collect()))
        .collect();
    deploy_order(&after).into_iter().map(String::from).collect()
}

#[test]
fn without_dependencies_the_order_is_kept() {
    assert_eq!(
        order(&[("b", &[]), ("a", &[]), ("c", &[])]),
        ["b", "a", "c"]
    );
}

#[test]
fn a_service_comes_after_the_ones_it_names() {
    assert_eq!(order(&[("web", &["db"]), ("db", &[])]), ["db", "web"]);
}

#[test]
fn chains_are_followed() {
    assert_eq!(
        order(&[("c", &["b"]), ("b", &["a"]), ("a", &[])]),
        ["a", "b", "c"]
    );
}

#[test]
fn a_service_that_is_not_being_deployed_forces_nothing() {
    assert_eq!(order(&[("web", &["db"]), ("x", &[])]), ["web", "x"]);
}

#[test]
fn a_cycle_still_deploys_everything_once() {
    let result = order(&[("a", &["b"]), ("b", &["a"]), ("c", &[])]);
    assert_eq!(result.len(), 3);
    for name in ["a", "b", "c"] {
        assert!(result.contains(&name.to_string()), "{name}");
    }
}

#[test]
fn a_service_that_names_itself_is_ignored() {
    assert_eq!(order(&[("a", &["a"])]), ["a"]);
}

#[test]
fn splits_a_command_like_a_shell_would_without_running_one() {
    assert_eq!(
        split_command("php artisan down").unwrap(),
        ["php", "artisan", "down"]
    );
    assert_eq!(
        split_command(r#"sh -c 'echo "hi there"; exit 0'"#).unwrap(),
        ["sh", "-c", r#"echo "hi there"; exit 0"#]
    );
    assert_eq!(
        split_command(r#"echo "a b" c"#).unwrap(),
        ["echo", "a b", "c"]
    );
    assert_eq!(split_command("  a   b ").unwrap(), ["a", "b"]);
}

#[test]
fn a_command_with_an_open_quote_or_nothing_in_it_is_an_error() {
    assert!(split_command("echo 'oops").is_err());
    assert!(split_command("echo \"oops").is_err());
    assert!(split_command("   ").is_err());
}
