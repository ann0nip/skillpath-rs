//! Identifiers and the enums the planner shares.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::fmt;

/// A skill id from `skills.json`. The starter kit uses numbers, so this is a
/// `u32`, not the string the design sketch showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SkillId(pub(in crate::domain) u32);

impl SkillId {
    /// The numeric id. Outside the domain, build one with `Catalog::skill_id`.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for SkillId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A goal preset id from the goals document.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GoalId(String);

impl GoalId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GoalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for GoalId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for GoalId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// How well someone knows a skill, from least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    None,
    Aware,
    Working,
    Fluent,
}

impl Level {
    /// Working or better counts as knowing a skill, for transfers and prerequisites.
    pub fn is_known(self) -> bool {
        self >= Self::Working
    }
}

/// What the learner does with a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Skip,
    Review,
    Learn,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Skip => "skip",
            Self::Review => "review",
            Self::Learn => "learn",
        })
    }
}

/// Identity of one stored plan. Append-only: a new revision gets a new id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RevisionId(pub u64);

impl fmt::Display for RevisionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Why a revision was created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionSource {
    Initial,
    Replan,
    UserEdit,
    /// A learner applied a coach proposal. Older files never contain this.
    Agent,
}

/// Where a profile field came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Llm,
    Rules,
    User,
}

/// Hard prerequisites order the plan. Soft ones do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrereqKind {
    Hard,
    Soft,
}

/// How much a known skill carries over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    Full,
    Partial,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prereq {
    pub id: SkillId,
    pub kind: PrereqKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    pub from: SkillId,
    pub strength: Strength,
    pub why: String,
}

/// Curated cost, prerequisites, and transfers for one skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillMeta {
    pub id: SkillId,
    pub minutes: u16,
    pub requires: Vec<Prereq>,
    pub transfers_from: Vec<Transfer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalSkill {
    pub skill_id: SkillId,
    pub level: Level,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    pub id: GoalId,
    pub name: String,
    pub required: Vec<GoalSkill>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSkill {
    pub skill_id: SkillId,
    pub level: Level,
    /// The planner ignores it. The coach does not: since D10, a cited source
    /// with years set needs at least [`crate::domain::MIN_SOURCE_YEARS`] of them.
    pub years: Option<u16>,
    pub origin: Origin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Availability {
    pub minutes_per_day: u16,
    /// How many days of each Monday-first week are study days.
    /// 5 is Monday through Friday. 7 is every day. 1 is Monday only.
    pub days_per_week: u8,
    /// Collected and shown. It does not change the missed-day schedule.
    pub target_date: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub skills: Vec<ProfileSkill>,
    pub availability: Availability,
    pub goal_id: GoalId,
}

impl Profile {
    /// The strongest listed level, or [`Level::None`] when the skill is absent.
    pub fn level(&self, id: SkillId) -> Level {
        self.skills
            .iter()
            .filter(|skill| skill.skill_id == id)
            .map(|skill| skill.level)
            .max()
            .unwrap_or(Level::None)
    }

    /// The most years listed for a skill, or `None` when no entry gives years.
    pub fn years(&self, id: SkillId) -> Option<u16> {
        self.skills
            .iter()
            .filter(|skill| skill.skill_id == id)
            .filter_map(|skill| skill.years)
            .max()
    }
}
