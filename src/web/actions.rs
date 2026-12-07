//! One function per user action. Handlers only parse the form and render.

use super::error::AppError;
use super::store::Memory;
use super::AppState;
use crate::domain::{
    complete_block, initial_revision, next_block, replan_goal, replan_missed_day, Availability,
    Level, Origin, Profile, ProfileSkill, RevisionLog,
};
use chrono::NaiveDate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apply {
    Saved,
    Changed,
    Stale,
    Unchanged,
}

#[derive(Debug, serde::Deserialize)]
pub struct ProfileForm {
    pub goal_id: String,
    pub minutes_per_day: u16,
    pub days_per_week: u8,
    pub target_date: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct SkillForm {
    /// Typed text from the picker: an exact skill name or a skill id. Any
    /// other text is rejected.
    pub skill_id: String,
    pub level: String,
    pub years: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RemoveForm {
    pub skill_id: u32,
}

#[derive(Debug, serde::Deserialize)]
pub struct AvailabilityForm {
    pub minutes_per_day: u16,
    pub days_per_week: u8,
    pub target_date: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct GoalForm {
    pub goal_id: String,
    pub revision_id: Option<u64>,
}

#[derive(Debug, serde::Deserialize)]
pub struct RevisionForm {
    pub revision_id: u64,
}

pub async fn create_profile(state: &AppState, form: ProfileForm) -> Result<(), AppError> {
    let goal = state
        .catalog
        .goal(&form.goal_id)
        .ok_or(AppError::UnknownGoal)?;
    let availability = availability(form.minutes_per_day, form.days_per_week, form.target_date)?;
    state
        .store
        .edit(|memory| {
            if memory.profile.is_some() {
                return Err(AppError::Form("A profile is already saved."));
            }
            memory.profile = Some(Profile {
                skills: Vec::new(),
                availability,
                goal_id: goal.id.clone(),
            });
            Ok(())
        })
        .await
}

pub async fn save_skill(state: &AppState, form: SkillForm) -> Result<(), AppError> {
    let skill_id = picked_skill(state, &form.skill_id)?;
    let level = level(&form.level)?;
    let years = years(form.years)?;
    state
        .store
        .edit(|memory| {
            let Some(profile) = memory.profile.as_mut() else {
                return Err(AppError::Form("Save a profile first."));
            };
            if let Some(existing) = profile
                .skills
                .iter_mut()
                .find(|skill| skill.skill_id == skill_id)
            {
                existing.level = level;
                existing.years = years;
                existing.origin = Origin::User;
            } else {
                profile.skills.push(ProfileSkill {
                    skill_id,
                    level,
                    years,
                    origin: Origin::User,
                });
            }
            profile.skills.sort_by_key(|skill| skill.skill_id);
            Ok(())
        })
        .await
}

pub async fn remove_skill(state: &AppState, form: RemoveForm) -> Result<(), AppError> {
    let skill_id = state
        .catalog
        .skill_id(form.skill_id)
        .ok_or(AppError::UnknownSkill)?;
    state
        .store
        .edit(|memory| {
            let Some(profile) = memory.profile.as_mut() else {
                return Err(AppError::Form("Save a profile first."));
            };
            profile.skills.retain(|skill| skill.skill_id != skill_id);
            Ok(())
        })
        .await
}

pub async fn save_availability(
    state: &AppState,
    form: AvailabilityForm,
) -> Result<Apply, AppError> {
    let availability = availability(form.minutes_per_day, form.days_per_week, form.target_date)?;
    state
        .store
        .edit(|memory| {
            let schedule_changed = {
                let Some(profile) = memory.profile.as_mut() else {
                    return Err(AppError::Form("Save a profile first."));
                };
                let changed = profile.availability.minutes_per_day != availability.minutes_per_day
                    || profile.availability.days_per_week != availability.days_per_week;
                profile.availability = availability;
                changed
            };
            // A target date does not change the schedule. Re-planning it would
            // record an empty revision and stale every other open form.
            if memory.log.is_none() || !schedule_changed {
                return Ok(Apply::Saved);
            }
            let profile = memory
                .profile
                .as_ref()
                .ok_or(AppError::Form("Save a profile first."))?;
            let Some(latest) = memory.latest() else {
                return Err(AppError::Store);
            };
            let goal = state
                .catalog
                .goal(latest.goal_id.as_str())
                .ok_or(AppError::UnknownGoal)?;
            let revision = replan_goal(
                latest,
                profile,
                goal,
                &state.catalog,
                state.config.block_minutes,
                state.clock.as_ref(),
            )?;
            set_profile_goal(memory, goal.id.clone());
            memory
                .log
                .as_mut()
                .ok_or(AppError::Store)?
                .record(revision)?;
            Ok(Apply::Changed)
        })
        .await
}

pub async fn set_goal(state: &AppState, form: GoalForm) -> Result<Apply, AppError> {
    let goal = state
        .catalog
        .goal(&form.goal_id)
        .ok_or(AppError::UnknownGoal)?;
    state
        .store
        .edit(|memory| {
            if memory.profile.is_none() {
                return Err(AppError::Form("Save a profile first."));
            }
            if memory.log.is_none() {
                set_profile_goal(memory, goal.id.clone());
                return Ok(Apply::Saved);
            }
            let Some(revision_id) = form.revision_id else {
                return Err(AppError::Form("Missing revision."));
            };
            let Some(latest) = memory.latest() else {
                return Err(AppError::Store);
            };
            if latest.id.0 != revision_id {
                return Ok(Apply::Stale);
            }
            if latest.goal_id == goal.id {
                set_profile_goal(memory, goal.id.clone());
                return Ok(Apply::Saved);
            }
            let profile = memory
                .profile
                .as_ref()
                .ok_or(AppError::Form("Save a profile first."))?;
            let revision = replan_goal(
                latest,
                profile,
                goal,
                &state.catalog,
                state.config.block_minutes,
                state.clock.as_ref(),
            )?;
            set_profile_goal(memory, goal.id.clone());
            memory
                .log
                .as_mut()
                .ok_or(AppError::Store)?
                .record(revision)?;
            Ok(Apply::Changed)
        })
        .await
}

pub async fn build_plan(state: &AppState) -> Result<Apply, AppError> {
    state
        .store
        .edit(|memory| {
            if memory.log.is_some() {
                return Ok(Apply::Unchanged);
            }
            let profile = memory
                .profile
                .as_ref()
                .ok_or(AppError::Form("Save a profile first."))?;
            let goal = state
                .catalog
                .goal(profile.goal_id.as_str())
                .ok_or(AppError::UnknownGoal)?;
            let revision = initial_revision(
                profile,
                goal,
                &state.catalog,
                state.config.block_minutes,
                state.clock.as_ref(),
            )?;
            memory.log = Some(RevisionLog::start(revision)?);
            Ok(Apply::Changed)
        })
        .await
}

pub async fn update_path(state: &AppState, form: RevisionForm) -> Result<Apply, AppError> {
    state
        .store
        .edit(|memory| {
            let Some(latest) = memory.latest() else {
                return Err(AppError::Form("Build a path first."));
            };
            if latest.id.0 != form.revision_id {
                return Ok(Apply::Stale);
            }
            let profile = memory
                .profile
                .as_ref()
                .ok_or(AppError::Form("Save a profile first."))?;
            let goal = state
                .catalog
                .goal(latest.goal_id.as_str())
                .ok_or(AppError::UnknownGoal)?;
            // Rules rebuild. A coach change stays only when that step already has finished blocks.
            let revision = replan_goal(
                latest,
                profile,
                goal,
                &state.catalog,
                state.config.block_minutes,
                state.clock.as_ref(),
            )?;
            set_profile_goal(memory, goal.id.clone());
            memory
                .log
                .as_mut()
                .ok_or(AppError::Store)?
                .record(revision)?;
            Ok(Apply::Changed)
        })
        .await
}

pub async fn mark_done(state: &AppState, form: RevisionForm) -> Result<Apply, AppError> {
    state
        .store
        .edit(|memory| {
            let Some(latest) = memory.latest() else {
                return Err(AppError::Form("Build a path first."));
            };
            if latest.id.0 != form.revision_id {
                return Ok(Apply::Stale);
            }
            let profile = memory
                .profile
                .as_ref()
                .ok_or(AppError::Form("Save a profile first."))?;
            let Some(next) = next_block(&latest.plan) else {
                return Err(AppError::Form("Nothing left to mark done."));
            };
            let revision = complete_block(
                latest,
                next.step.skill_id,
                next.block.part,
                profile,
                state.clock.as_ref(),
            )?;
            memory
                .log
                .as_mut()
                .ok_or(AppError::Store)?
                .record(revision)?;
            Ok(Apply::Changed)
        })
        .await
}

pub async fn cant_today(state: &AppState, form: RevisionForm) -> Result<Apply, AppError> {
    state
        .store
        .edit(|memory| {
            let Some(latest) = memory.latest() else {
                return Err(AppError::Form("Build a path first."));
            };
            if latest.id.0 != form.revision_id {
                return Ok(Apply::Stale);
            }
            let profile = memory
                .profile
                .as_ref()
                .ok_or(AppError::Form("Save a profile first."))?;
            let revision = replan_missed_day(latest, profile, state.clock.as_ref())?;
            memory
                .log
                .as_mut()
                .ok_or(AppError::Store)?
                .record(revision)?;
            Ok(Apply::Changed)
        })
        .await
}

/// The skill named in the form: an exact catalog name, as the picker fills it
/// in, or a skill id. Anything else asks for a pick from the list.
fn picked_skill(state: &AppState, raw: &str) -> Result<crate::domain::SkillId, AppError> {
    let picked = match raw.trim().parse::<u32>() {
        Ok(id) => state.catalog.skill_id(id),
        Err(_) => state.catalog.skill_named(raw),
    };
    picked.ok_or(AppError::Form("Pick a skill from the list."))
}

fn set_profile_goal(memory: &mut Memory, goal_id: crate::domain::GoalId) {
    if let Some(profile) = memory.profile.as_mut() {
        profile.goal_id = goal_id;
    }
}

fn availability(
    minutes_per_day: u16,
    days_per_week: u8,
    target_date: Option<String>,
) -> Result<Availability, AppError> {
    if minutes_per_day == 0 {
        return Err(crate::domain::PlanError::NoDailyMinutes.into());
    }
    if !(1..=7).contains(&days_per_week) {
        return Err(crate::domain::PlanError::BadDaysPerWeek.into());
    }
    Ok(Availability {
        minutes_per_day,
        days_per_week,
        target_date: date(target_date)?,
    })
}

fn date(raw: Option<String>) -> Result<Option<NaiveDate>, AppError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| AppError::Form("The target date must be a real date."))
}

fn years(raw: Option<String>) -> Result<Option<u16>, AppError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    raw.parse()
        .map(Some)
        .map_err(|_| AppError::Form("Years must be a whole number."))
}

fn level(raw: &str) -> Result<Level, AppError> {
    match raw {
        "aware" => Ok(Level::Aware),
        "working" => Ok(Level::Working),
        "fluent" => Ok(Level::Fluent),
        _ => Err(AppError::Form("Level must be aware, working, or fluent.")),
    }
}
