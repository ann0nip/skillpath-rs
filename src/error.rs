use std::fmt;

#[derive(Debug)]
pub enum Error {
    SkillNotFound(u32),
    ProfileNotFound(String),
    InvalidSkillGraph(String),
    StorageError(String),
    IoError(std::io::Error),
    JsonError(serde_json::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::SkillNotFound(id) => write!(f, "Skill not found: {}", id),
            Error::ProfileNotFound(id) => write!(f, "Profile not found: {}", id),
            Error::InvalidSkillGraph(msg) => write!(f, "Invalid skill graph: {}", msg),
            Error::StorageError(msg) => write!(f, "Storage error: {}", msg),
            Error::IoError(e) => write!(f, "IO error: {}", e),
            Error::JsonError(e) => write!(f, "JSON error: {}", e),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::IoError(err)
    }
}

impl From<serde_json::Error> for Error {
    fn from(err: serde_json::Error) -> Self {
        Error::JsonError(err)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
