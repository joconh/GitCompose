//! Custom actions: commands a service offers as buttons, defined in the
//! `actions.yml` next to its compose file.

use chrono::{DateTime, Utc};

/// Name of the manifest, in the service directory.
pub const MANIFEST: &str = "actions.yml";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Blue,
    Green,
    Red,
    Yellow,
    Orange,
    Indigo,
    Purple,
    Pink,
    Gray,
}

impl Color {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "blue" => Self::Blue,
            "green" => Self::Green,
            "red" => Self::Red,
            "yellow" => Self::Yellow,
            "orange" => Self::Orange,
            "indigo" => Self::Indigo,
            "purple" => Self::Purple,
            "pink" => Self::Pink,
            "gray" => Self::Gray,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Red => "red",
            Self::Yellow => "yellow",
            Self::Orange => "orange",
            Self::Indigo => "indigo",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Gray => "gray",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub name: String,
    pub icon: Option<String>,
    pub color: Color,
    pub command: String,
    pub confirm: bool,
    pub description: Option<String>,
}

impl Action {
    /// Checks one entry. `name` and `command` must not be blank and `color`,
    /// when given, must be one of the known ones.
    pub fn new(
        name: Option<&str>,
        icon: Option<&str>,
        color: Option<&str>,
        command: Option<&str>,
        confirm: bool,
        description: Option<&str>,
    ) -> Result<Self, String> {
        let name = name
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .ok_or("an action needs a name")?;
        let command = command
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| format!("action {name:?} needs a command"))?;
        let color = match color {
            None => Color::default(),
            Some(c) => Color::parse(c).ok_or_else(|| {
                format!(
                    "action {name:?} has an unknown color {c:?} (use blue, green, red, yellow, \
                     orange, indigo, purple, pink or gray)"
                )
            })?,
        };
        let optional = |v: Option<&str>| {
            v.map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        Ok(Self {
            name: name.to_string(),
            icon: optional(icon),
            color,
            command: command.to_string(),
            confirm,
            description: optional(description),
        })
    }
}

/// Names must be unique: they identify the action in a request.
pub fn check_unique(actions: &[Action]) -> Result<(), String> {
    for (index, action) in actions.iter().enumerate() {
        if actions[..index].iter().any(|a| a.name == action.name) {
            return Err(format!("the action {:?} is defined twice", action.name));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    Failed,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// One execution of an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRun {
    pub service: String,
    pub action: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub outcome: Outcome,
    /// What the command printed, scrubbed and cut to a sensible size. When it
    /// failed, the reason comes last.
    pub output: String,
}
