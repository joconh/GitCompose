//! `<bw:ITEM:FIELD>` placeholders.

use std::fmt;
use std::sync::LazyLock;

use regex::{Captures, Regex};

static PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<bw:([^:]+):([^>]+)>").expect("valid pattern"));

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Placeholder {
    /// Name or id of the vault item.
    pub item: String,
    /// `password`, `username` or a custom field name.
    pub field: String,
}

impl Placeholder {
    fn from_captures(captures: &Captures) -> Self {
        Self {
            item: captures[1].to_string(),
            field: captures[2].to_string(),
        }
    }
}

impl fmt::Display for Placeholder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<bw:{}:{}>", self.item, self.field)
    }
}

/// Distinct placeholders in order of first appearance.
pub fn find_placeholders(content: &str) -> Vec<Placeholder> {
    let mut found = Vec::new();
    for captures in PATTERN.captures_iter(content) {
        let placeholder = Placeholder::from_captures(&captures);
        if !found.contains(&placeholder) {
            found.push(placeholder);
        }
    }
    found
}

/// Replaces every placeholder, or returns those that could not be resolved.
pub fn inject(
    content: &str,
    mut resolve: impl FnMut(&Placeholder) -> Option<String>,
) -> Result<String, Vec<Placeholder>> {
    let mut missing = Vec::new();
    let injected = PATTERN.replace_all(content, |captures: &Captures| {
        let placeholder = Placeholder::from_captures(captures);
        resolve(&placeholder).unwrap_or_else(|| {
            if !missing.contains(&placeholder) {
                missing.push(placeholder);
            }
            String::new()
        })
    });
    if missing.is_empty() {
        Ok(injected.into_owned())
    } else {
        Err(missing)
    }
}

/// A compose file with its secrets taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Externalized {
    /// The file, with each placeholder replaced by `${GIT_COMPOSE_SECRET_n}`.
    pub content: String,
    /// Variable names and the secrets they carry, in order of first use.
    pub variables: Vec<(String, String)>,
}

/// Replaces placeholders by references to environment variables instead of
/// pasting the secrets in.
///
/// A secret pasted into YAML can change meaning (quotes, `#`, line breaks) and
/// is then read again by Compose's `$` interpolation. As a variable it reaches
/// the container exactly as stored. Returns the placeholders that could not be
/// resolved otherwise.
pub fn externalize(
    content: &str,
    mut resolve: impl FnMut(&Placeholder) -> Option<String>,
) -> Result<Externalized, Vec<Placeholder>> {
    let placeholders = find_placeholders(content);
    let mut variables = Vec::new();
    let mut missing = Vec::new();
    for placeholder in &placeholders {
        match resolve(placeholder) {
            Some(value) => {
                variables.push((format!("GIT_COMPOSE_SECRET_{}", variables.len()), value))
            }
            None => missing.push(placeholder.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(missing);
    }
    let rewritten = PATTERN.replace_all(content, |captures: &Captures| {
        let placeholder = Placeholder::from_captures(captures);
        let index = placeholders
            .iter()
            .position(|p| *p == placeholder)
            .expect("every placeholder was found above");
        format!("${{GIT_COMPOSE_SECRET_{index}}}")
    });
    Ok(Externalized {
        content: rewritten.into_owned(),
        variables,
    })
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct VaultItem {
    pub username: Option<String>,
    pub password: Option<String>,
    pub fields: Vec<(String, String)>,
}

impl VaultItem {
    pub fn field(&self, name: &str) -> Option<&str> {
        match name {
            "password" => self.password.as_deref(),
            "username" => self.username.as_deref(),
            _ => self
                .fields
                .iter()
                .find(|(field, _)| field == name)
                .map(|(_, value)| value.as_str()),
        }
    }
}

/// Whether a compose file reads the variable `name`: `$NAME`, `${NAME}` or
/// `${NAME:-default}` and the like. `$$` is Compose's way to write a literal
/// `$`, so `$$NAME` is not a reference.
pub fn references(content: &str, name: &str) -> bool {
    let bytes = content.as_bytes();
    let is_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'$' {
            i += 1;
            continue;
        }
        if bytes.get(i + 1) == Some(&b'$') {
            i += 2;
            continue;
        }
        let braced = bytes.get(i + 1) == Some(&b'{');
        let start = i + 1 + usize::from(braced);
        let end = bytes[start..]
            .iter()
            .position(|b| !is_name(*b))
            .map_or(bytes.len(), |n| start + n);
        if &content[start..end] == name {
            return true;
        }
        i = start;
    }
    false
}
