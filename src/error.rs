use thiserror::Error;

#[derive(Error, Debug)]
pub enum ServiceError {
    #[error("Skill not found: {0}")]
    SkillNotFound(u32),

    #[error("Invalid skill data: {0}")]
    InvalidSkillData(String),
}

pub type Result<T> = std::result::Result<T, ServiceError>;
