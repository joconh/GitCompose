use git_compose_domain::actions::{Action, Color, check_unique};

fn action(name: &str) -> Action {
    Action::new(Some(name), None, None, Some("true"), false, None).unwrap()
}

#[test]
fn takes_defaults_for_what_is_left_out() {
    let a = action("Backup");
    assert_eq!(a.color, Color::Blue);
    assert!(!a.confirm);
    assert_eq!(a.icon, None);
    assert_eq!(a.description, None);
}

#[test]
fn trims_and_keeps_every_field() {
    let a = Action::new(
        Some(" Restart "),
        Some("refresh"),
        Some("orange"),
        Some(" docker restart db "),
        true,
        Some("Restarts it"),
    )
    .unwrap();
    assert_eq!(a.name, "Restart");
    assert_eq!(a.command, "docker restart db");
    assert_eq!(a.color, Color::Orange);
    assert_eq!(a.icon.as_deref(), Some("refresh"));
    assert!(a.confirm);
}

#[test]
fn needs_a_name_and_a_command() {
    assert!(Action::new(None, None, None, Some("x"), false, None).is_err());
    assert!(Action::new(Some("  "), None, None, Some("x"), false, None).is_err());
    assert!(Action::new(Some("a"), None, None, None, false, None).is_err());
    assert!(Action::new(Some("a"), None, None, Some(" "), false, None).is_err());
}

#[test]
fn rejects_an_unknown_color() {
    let error = Action::new(Some("a"), None, Some("teal"), Some("x"), false, None).unwrap_err();
    assert!(error.contains("teal"), "{error}");
}

#[test]
fn names_are_unique() {
    assert!(check_unique(&[action("a"), action("b")]).is_ok());
    assert!(check_unique(&[action("a"), action("a")]).is_err());
}
