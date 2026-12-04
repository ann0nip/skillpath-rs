use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub id: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SkillLevel {
    Beginner,
    Intermediate,
    Advanced,
    Expert,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSkill {
    pub skill_id: u32,
    pub level: SkillLevel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub experience_months: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub current_skills: Vec<UserSkill>,
    pub goal: String,
    #[serde(default)]
    pub created_at: String,
}

impl Profile {
    pub fn new(name: String, current_skills: Vec<UserSkill>, goal: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            current_skills,
            goal,
            created_at: chrono::Utc::now().to_rfc3339(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Gap {
    pub skill_id: u32,
    pub skill_name: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prerequisites: Option<Vec<u32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GapAnalysis {
    pub profile_id: String,
    pub missing_skills: Vec<Gap>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningStep {
    pub skill_id: u32,
    pub skill_name: String,
    pub estimated_hours: u32,
    pub order: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prerequisites: Option<Vec<u32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningPath {
    pub profile_id: String,
    pub steps: Vec<LearningStep>,
    pub total_hours: u32,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateProfileRequest {
    pub name: String,
    pub current_skills: Vec<UserSkill>,
    pub goal: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateProfileRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_skills: Option<Vec<UserSkill>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AddSkillToGapRequest {
    pub skill_id: u32,
    pub reason: String,
}
