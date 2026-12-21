//! Ported from tests/unit/test_injector.py and test_bw_manager.py
use git_compose_domain::secrets::{
    Placeholder, VaultItem, externalize, find_placeholders, inject, references,
};

fn placeholder(item: &str, field: &str) -> Placeholder {
    Placeholder {
        item: item.into(),
        field: field.into(),
    }
}

#[test]
fn finds_each_distinct_placeholder_once() {
    let content = "a: <bw:db:password>\nb: <bw:api:KEY>\nc: <bw:db:password>";
    assert_eq!(
        find_placeholders(content),
        vec![placeholder("db", "password"), placeholder("api", "KEY")]
    );
    assert_eq!(
        placeholder("db", "password").to_string(),
        "<bw:db:password>"
    );
}

#[test]
fn replaces_resolved_placeholders() {
    let result = inject("password: <bw:mydb:password>", |p| {
        (p == &placeholder("mydb", "password")).then(|| "secret123".to_string())
    });
    assert_eq!(result.unwrap(), "password: secret123");
}

#[test]
fn a_secret_containing_replacement_syntax_is_inserted_literally() {
    let result = inject("p: <bw:a:b>", |_| Some("$1\\x".to_string()));
    assert_eq!(result.unwrap(), "p: $1\\x");
}

#[test]
fn reports_every_unresolved_placeholder() {
    let missing = inject("<bw:ok:f> <bw:x:f> <bw:y:f>", |p| {
        (p.item == "ok").then(|| "v".into())
    })
    .unwrap_err();
    assert_eq!(missing, vec![placeholder("x", "f"), placeholder("y", "f")]);
}

#[test]
fn reads_login_and_custom_fields() {
    let item = VaultItem {
        username: Some("admin".into()),
        password: Some("secret_pass".into()),
        fields: vec![("API_KEY".into(), "12345".into())],
    };
    assert_eq!(item.field("password"), Some("secret_pass"));
    assert_eq!(item.field("username"), Some("admin"));
    assert_eq!(item.field("API_KEY"), Some("12345"));
    assert_eq!(item.field("nope"), None);
}

fn lookup(p: &Placeholder) -> Option<String> {
    Some(format!("value-of-{}-{}", p.item, p.field))
}

#[test]
fn moves_secrets_out_of_the_file_into_variables() {
    let result = externalize("a: <bw:db:password>\nb: x<bw:api:KEY>y", lookup).unwrap();
    assert_eq!(
        result.content,
        "a: ${GIT_COMPOSE_SECRET_0}\nb: x${GIT_COMPOSE_SECRET_1}y"
    );
    assert_eq!(
        result.variables,
        [
            (
                "GIT_COMPOSE_SECRET_0".to_string(),
                "value-of-db-password".to_string()
            ),
            (
                "GIT_COMPOSE_SECRET_1".to_string(),
                "value-of-api-KEY".to_string()
            ),
        ]
    );
}

#[test]
fn the_same_placeholder_shares_one_variable() {
    let result = externalize("<bw:db:password> <bw:db:password> <bw:db:username>", lookup).unwrap();
    assert_eq!(
        result.content,
        "${GIT_COMPOSE_SECRET_0} ${GIT_COMPOSE_SECRET_0} ${GIT_COMPOSE_SECRET_1}"
    );
    assert_eq!(result.variables.len(), 2);
}

#[test]
fn whatever_a_secret_contains_stays_out_of_the_file() {
    let nasty = "p$$w\"rd' #: \\ ${HOME} \n<bw:x:y>";
    let result = externalize("pw: <bw:db:password>", |_| Some(nasty.to_string())).unwrap();
    assert_eq!(result.content, "pw: ${GIT_COMPOSE_SECRET_0}");
    assert_eq!(result.variables[0].1, nasty);
}

#[test]
fn externalizing_reports_every_unresolved_placeholder() {
    let missing = externalize("<bw:ok:f> <bw:x:f> <bw:y:f>", |p| {
        (p.item == "ok").then(|| "v".into())
    })
    .unwrap_err();
    assert_eq!(missing, vec![placeholder("x", "f"), placeholder("y", "f")]);
}

#[test]
fn a_file_without_placeholders_is_unchanged() {
    let result = externalize("image: nginx # ${TZ}", lookup).unwrap();
    assert_eq!(result.content, "image: nginx # ${TZ}");
    assert!(result.variables.is_empty());
}

#[test]
fn finds_every_way_to_read_a_variable() {
    assert!(references("image: $TAG", "TAG"));
    assert!(references("image: ${TAG}", "TAG"));
    assert!(references("image: ${TAG:-latest}", "TAG"));
    assert!(references("image: ${TAG?missing}", "TAG"));
    assert!(references("a: $TAG\nb: 1", "TAG"));
}

#[test]
fn does_not_mistake_other_text_for_a_reference() {
    assert!(!references("image: ${TAG_OLD}", "TAG"));
    assert!(!references("image: $TAGS", "TAG"));
    assert!(!references("echo $$TAG", "TAG"));
    assert!(!references("TAG: 1", "TAG"));
    assert!(!references("cost: 5$", "TAG"));
}
