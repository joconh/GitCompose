use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use git_compose_application::Users;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{Clock, NewUser, PasswordHasher, UserStore};
use git_compose_domain::user::{Role, Source, User};

/// The user, the password hash and the OIDC subject.
type Row = (User, Option<String>, Option<String>);

#[derive(Default)]
struct Store {
    rows: Mutex<Vec<Row>>,
}

#[async_trait]
impl UserStore for Store {
    async fn create(&self, new: &NewUser, at: DateTime<Utc>) -> Result<User> {
        let mut rows = self.rows.lock().unwrap();
        if rows
            .iter()
            .any(|(u, ..)| u.username.eq_ignore_ascii_case(&new.username))
        {
            return Err(Error::Invalid("That username is taken".into()));
        }
        let user = User {
            id: rows.len() as i64 + 1,
            username: new.username.clone(),
            role: new.role,
            source: new.source,
            email: new.email.clone(),
            disabled: false,
            must_change: new.must_change,
            created_at: at,
            last_login: None,
        };
        rows.push((
            user.clone(),
            new.password_hash.clone(),
            new.oidc_subject.clone(),
        ));
        Ok(user)
    }
    async fn get(&self, id: i64) -> Result<Option<User>> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .find(|(u, ..)| u.id == id)
            .map(|r| r.0.clone()))
    }
    async fn find(&self, name: &str) -> Result<Option<(User, Option<String>)>> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .find(|(u, ..)| u.username.eq_ignore_ascii_case(name))
            .map(|r| (r.0.clone(), r.1.clone())))
    }
    async fn find_subject(&self, subject: &str) -> Result<Option<User>> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.2.as_deref() == Some(subject))
            .map(|r| r.0.clone()))
    }
    async fn list(&self) -> Result<Vec<User>> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.0.clone())
            .collect())
    }
    async fn set_role(&self, id: i64, role: Role) -> Result<()> {
        self.edit(id, |u, _| u.role = role);
        Ok(())
    }
    async fn set_email(&self, id: i64, email: Option<&str>) -> Result<()> {
        self.edit(id, |u, _| u.email = email.map(str::to_string));
        Ok(())
    }
    async fn set_disabled(&self, id: i64, disabled: bool) -> Result<()> {
        self.edit(id, |u, _| u.disabled = disabled);
        Ok(())
    }
    async fn set_password(&self, id: i64, hash: &str, must_change: bool) -> Result<()> {
        self.edit(id, |u, h| {
            *h = Some(hash.to_string());
            u.must_change = must_change;
        });
        Ok(())
    }
    async fn delete(&self, id: i64) -> Result<()> {
        self.rows.lock().unwrap().retain(|r| r.0.id != id);
        Ok(())
    }
    async fn touch_login(&self, id: i64, at: DateTime<Utc>) -> Result<()> {
        self.edit(id, |u, _| u.last_login = Some(at));
        Ok(())
    }
    async fn enabled_admins(&self) -> Result<usize> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.0.role == Role::Admin && !r.0.disabled)
            .count())
    }
}

impl Store {
    fn edit(&self, id: i64, change: impl FnOnce(&mut User, &mut Option<String>)) {
        let mut rows = self.rows.lock().unwrap();
        if let Some(row) = rows.iter_mut().find(|r| r.0.id == id) {
            change(&mut row.0, &mut row.1);
        }
    }
}

/// "hashed:" and the password: enough to tell right from wrong.
struct Plain;

#[async_trait]
impl PasswordHasher for Plain {
    async fn hash(&self, password: &str) -> Result<String> {
        Ok(format!("hashed:{password}"))
    }
    async fn verify(&self, password: &str, hash: &str) -> bool {
        hash == format!("hashed:{password}")
    }
}

struct Now;
impl Clock for Now {
    fn now(&self) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000, 0).unwrap()
    }
}

fn users() -> Users {
    Users::new(Arc::new(Store::default()), Arc::new(Plain), Arc::new(Now))
}

const PASSWORD: &str = "correct horse battery";

#[tokio::test]
async fn creates_a_local_user_who_must_change_the_password_and_signs_in() {
    let users = users();
    let ana = users.create("Ana", PASSWORD, Role::Operator).await.unwrap();
    assert!(ana.must_change);
    assert_eq!(ana.source, Source::Local);
    let signed_in = users.authenticate("ana", PASSWORD).await.unwrap();
    assert_eq!(signed_in.id, ana.id);
    assert!(
        signed_in.last_login.is_none(),
        "the returned user is from before the sign-in"
    );
    assert!(
        users
            .get(ana.id)
            .await
            .unwrap()
            .unwrap()
            .last_login
            .is_some()
    );
}

#[tokio::test]
async fn refuses_bad_names_weak_passwords_and_taken_names() {
    let users = users();
    assert!(users.create("a b", PASSWORD, Role::Viewer).await.is_err());
    assert!(users.create("ana", "short", Role::Viewer).await.is_err());
    users.create("ana", PASSWORD, Role::Viewer).await.unwrap();
    let taken = users
        .create("ANA", PASSWORD, Role::Viewer)
        .await
        .unwrap_err();
    assert!(taken.to_string().contains("taken"));
}

#[tokio::test]
async fn every_way_to_fail_a_sign_in_gives_the_same_answer() {
    let users = users();
    let ana = users.create("ana", PASSWORD, Role::Viewer).await.unwrap();
    users.create("bob", PASSWORD, Role::Viewer).await.unwrap();
    users.set_disabled(ana.id, true).await.unwrap();
    let wrong = |r: Result<User>| r.unwrap_err().to_string();
    let messages = [
        wrong(users.authenticate("nobody", PASSWORD).await),
        wrong(users.authenticate("bob", "not the password").await),
        wrong(users.authenticate("ana", PASSWORD).await),
    ];
    assert!(
        messages.iter().all(|m| m == "Wrong username or password"),
        "{messages:?}"
    );
}

#[tokio::test]
async fn changing_a_password_needs_the_current_one() {
    let users = users();
    let ana = users.create("ana", PASSWORD, Role::Viewer).await.unwrap();
    assert!(
        users
            .change_password(ana.id, "wrong wrong wrong", "a new long password")
            .await
            .is_err()
    );
    assert!(
        users
            .change_password(ana.id, PASSWORD, PASSWORD)
            .await
            .is_err()
    );
    assert!(
        users
            .change_password(ana.id, PASSWORD, "short")
            .await
            .is_err()
    );
    users
        .change_password(ana.id, PASSWORD, "a new long password")
        .await
        .unwrap();
    assert!(!users.get(ana.id).await.unwrap().unwrap().must_change);
    assert!(users.authenticate("ana", PASSWORD).await.is_err());
    assert!(
        users
            .authenticate("ana", "a new long password")
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn an_administrators_reset_forces_a_change() {
    let users = users();
    let ana = users.create("ana", PASSWORD, Role::Viewer).await.unwrap();
    users
        .change_password(ana.id, PASSWORD, "my own password!")
        .await
        .unwrap();
    users
        .reset_password(ana.id, "temporary password")
        .await
        .unwrap();
    assert!(users.get(ana.id).await.unwrap().unwrap().must_change);
    assert!(
        users
            .authenticate("ana", "temporary password")
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn the_last_administrator_cannot_be_removed_demoted_or_disabled() {
    let users = users();
    let root = users.create("root", PASSWORD, Role::Admin).await.unwrap();
    for result in [
        users.set_role(root.id, Role::Operator).await.map(|_| ()),
        users.set_disabled(root.id, true).await.map(|_| ()),
        users.delete(root.id).await,
    ] {
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("last administrator")
        );
    }
    let other = users.create("other", PASSWORD, Role::Admin).await.unwrap();
    users.set_role(root.id, Role::Operator).await.unwrap();
    assert!(
        users.delete(other.id).await.is_err(),
        "now the other one is the last"
    );
}

#[tokio::test]
async fn an_oidc_user_is_created_once_and_follows_their_groups() {
    let users = users();
    let first = users
        .sign_in_with_oidc(
            "sub-1",
            "ana@example.com",
            Some("ana@example.com"),
            Some(Role::Viewer),
        )
        .await
        .unwrap();
    assert_eq!((first.source, first.role), (Source::Oidc, Role::Viewer));
    assert!(!first.must_change);

    let again = users
        .sign_in_with_oidc(
            "sub-1",
            "other-name",
            Some("new@example.com"),
            Some(Role::Admin),
        )
        .await
        .unwrap();
    assert_eq!(again.id, first.id, "the same person, found by subject");
    assert_eq!(again.role, Role::Admin, "the role follows the groups");
    assert_eq!(again.email.as_deref(), Some("new@example.com"));
    assert_eq!(users.list().await.unwrap().len(), 1);
}

#[tokio::test]
async fn no_matching_group_means_no_account_and_a_disabled_one_stays_out() {
    let users = users();
    let error = users
        .sign_in_with_oidc("s", "x", None, None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("None of your groups"));
    assert!(users.list().await.unwrap().is_empty());

    users.create("root", PASSWORD, Role::Admin).await.unwrap();
    let ana = users
        .sign_in_with_oidc("s", "ana", None, Some(Role::Viewer))
        .await
        .unwrap();
    users.set_disabled(ana.id, true).await.unwrap();
    assert!(
        users
            .sign_in_with_oidc("s", "ana", None, Some(Role::Viewer))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_oidc_name_that_is_taken_gets_a_suffix_and_has_no_password() {
    let users = users();
    let local = users.create("ana", PASSWORD, Role::Viewer).await.unwrap();
    let oidc = users
        .sign_in_with_oidc("s", "ana", None, Some(Role::Viewer))
        .await
        .unwrap();
    assert_eq!(oidc.username, "ana-2");
    assert_ne!(oidc.id, local.id);
    assert!(users.authenticate("ana-2", PASSWORD).await.is_err());
    assert!(
        users
            .reset_password(oidc.id, "some long password")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_oidc_administrator_is_not_demoted_when_they_are_the_last() {
    let users = users();
    users
        .sign_in_with_oidc("s", "root", None, Some(Role::Admin))
        .await
        .unwrap();
    let error = users
        .sign_in_with_oidc("s", "root", None, Some(Role::Viewer))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("last administrator"));
}
