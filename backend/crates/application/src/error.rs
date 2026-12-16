#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("{0} not found")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    /// The agent cannot take on new work.
    #[error("{0}")]
    Unavailable(String),
    /// An external system failed.
    #[error("{0}")]
    External(String),
}

pub type Result<T> = std::result::Result<T, Error>;
