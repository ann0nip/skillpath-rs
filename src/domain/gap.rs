//! Gap analysis. The same profile and goal always produce the same gap.

use super::catalog::Catalog;
use super::error::PlanError;
use super::types::{Goal, Level, Profile, SkillId};
use std::collections::{BTreeMap, BTreeSet};

/// One skill the learner still has to cover, or a goal skill already at the
/// required level, kept so the path can show a zero-minute skip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GapItem {
    pub skill_id: SkillId,
    pub current: Level,
    /// Set when the skill is a goal target. `None` when it was pulled in only as
    /// a hard prerequisite.
    pub required: Option<Level>,
    /// Lower comes first when the topological sort has a choice.
    /// Prerequisites inherit the priority of the goal skill they support.
    pub goal_priority: usize,
}

/// The skills a plan is built from, in skill-id order. [`super::plan::plan`]
/// sorts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    pub skills: Vec<GapItem>,
}

/// Target skills below the required level, plus unmet hard prerequisites.
///
/// A hard prerequisite is unmet when the learner is below [`Level::Working`].
/// Soft prerequisites are ignored. The result does not depend on call order.
pub fn gap(profile: &Profile, goal: &Goal, catalog: &Catalog) -> Result<Gap, PlanError> {
    let items = below_required(profile, goal, catalog)?;
    Ok(finish(items, goal, catalog))
}

/// The gap, plus every goal skill the learner already meets.
///
/// A met target is not part of the gap. The path still lists it, as a
/// zero-minute skip, whatever the level is.
pub(crate) fn skills_to_plan(
    profile: &Profile,
    goal: &Goal,
    catalog: &Catalog,
) -> Result<Gap, PlanError> {
    let mut items = below_required(profile, goal, catalog)?;
    let mut seen: BTreeSet<SkillId> = items.iter().map(|item| item.skill_id).collect();
    for required in &goal.required {
        let current = profile.level(required.skill_id);
        if current >= required.level && seen.insert(required.skill_id) {
            items.push(GapItem {
                skill_id: required.skill_id,
                current,
                required: Some(required.level),
                goal_priority: usize::MAX,
            });
        }
    }
    Ok(finish(items, goal, catalog))
}

/// Keeps `forced` skills in the set, even when the new goal no longer asks for them.
pub(crate) fn force_skills(
    mut gap: Gap,
    forced: &BTreeSet<SkillId>,
    profile: &Profile,
    goal: &Goal,
    catalog: &Catalog,
) -> Gap {
    let mut seen: BTreeSet<SkillId> = gap.skills.iter().map(|item| item.skill_id).collect();
    for id in forced {
        if seen.insert(*id) {
            gap.skills.push(GapItem {
                skill_id: *id,
                current: profile.level(*id),
                required: None,
                goal_priority: usize::MAX,
            });
        }
    }
    finish(gap.skills, goal, catalog)
}

fn below_required(
    profile: &Profile,
    goal: &Goal,
    catalog: &Catalog,
) -> Result<Vec<GapItem>, PlanError> {
    for skill in &profile.skills {
        if !catalog.contains(skill.skill_id) {
            return Err(PlanError::UnknownSkill(skill.skill_id));
        }
    }

    let mut included: BTreeMap<SkillId, Option<Level>> = BTreeMap::new();
    let mut queue = Vec::new();
    for required in &goal.required {
        if !catalog.contains(required.skill_id) {
            return Err(PlanError::UnknownSkill(required.skill_id));
        }
        if profile.level(required.skill_id) < required.level {
            queue.push(required.skill_id);
            included.insert(required.skill_id, Some(required.level));
        }
    }

    while let Some(id) = queue.pop() {
        for prereq in catalog.hard_prereqs(id) {
            if profile.level(prereq) >= Level::Working || included.contains_key(&prereq) {
                continue;
            }
            if !catalog.contains(prereq) {
                return Err(PlanError::UnknownSkill(prereq));
            }
            included.insert(prereq, None);
            queue.push(prereq);
        }
    }

    Ok(included
        .into_iter()
        .map(|(skill_id, required)| GapItem {
            skill_id,
            current: profile.level(skill_id),
            required,
            goal_priority: usize::MAX,
        })
        .collect())
}

fn finish(mut items: Vec<GapItem>, goal: &Goal, catalog: &Catalog) -> Gap {
    assign_priorities(&mut items, goal, catalog);
    items.sort_by_key(|item| item.skill_id);
    Gap { skills: items }
}

fn assign_priorities(items: &mut [GapItem], goal: &Goal, catalog: &Catalog) {
    let ids: BTreeSet<SkillId> = items.iter().map(|item| item.skill_id).collect();
    let mut rank = BTreeMap::new();
    for id in &ids {
        let own = goal
            .required
            .iter()
            .position(|required| required.skill_id == *id)
            .unwrap_or(usize::MAX);
        rank.insert(*id, own);
    }

    let rounds = ids.len();
    for _ in 0..rounds {
        let mut changed = false;
        for id in &ids {
            let Some(current) = rank.get(id).copied() else {
                continue;
            };
            for prereq in catalog.hard_prereqs(*id) {
                let Some(prereq_rank) = rank.get_mut(&prereq) else {
                    continue;
                };
                if *prereq_rank > current {
                    *prereq_rank = current;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

    for item in items {
        if let Some(priority) = rank.get(&item.skill_id).copied() {
            item.goal_priority = priority;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::Catalog;
    use crate::domain::types::{Availability, GoalId, Origin, Profile, ProfileSkill};

    fn catalog() -> Catalog {
        Catalog::from_strs(
            r#"[
                {"id":1,"name":"Ownership","parent_id":null},
                {"id":2,"name":"Borrowing","parent_id":1},
                {"id":3,"name":"Async","parent_id":1}
            ]"#,
            r#"[
                {"id":1,"minutes":40,"requires":[],"transfers_from":[]},
                {"id":2,"minutes":40,"requires":[{"id":1,"kind":"hard"}],"transfers_from":[]},
                {"id":3,"minutes":40,"requires":[{"id":2,"kind":"hard"},{"id":1,"kind":"soft"}],"transfers_from":[]}
            ]"#,
            r#"[{"id":"async","name":"Async","required":[{"skill_id":3,"level":"working"}]}]"#,
        )
        .expect("fixture catalog")
    }

    fn profile(skills: &[(u32, Level)]) -> Profile {
        Profile {
            skills: skills
                .iter()
                .map(|(id, level)| ProfileSkill {
                    skill_id: SkillId(*id),
                    level: *level,
                    years: None,
                    origin: Origin::User,
                })
                .collect(),
            availability: Availability {
                minutes_per_day: 60,
                days_per_week: 5,
                target_date: None,
            },
            goal_id: GoalId::new("async"),
        }
    }

    fn ids(gap: &Gap) -> Vec<u32> {
        gap.skills.iter().map(|item| item.skill_id.0).collect()
    }

    #[test]
    fn gap_is_identical_for_identical_inputs() {
        let catalog = catalog();
        let goal = catalog.goal("async").expect("goal");
        let profile = profile(&[(1, Level::Aware)]);
        let first = gap(&profile, goal, &catalog).expect("gap");
        let second = gap(&profile.clone(), goal, &catalog).expect("gap");
        assert_eq!(first, second);
        assert_eq!(ids(&first), vec![1, 2, 3]);
    }

    #[test]
    fn removing_a_profile_skill_updates_the_gap() {
        let catalog = catalog();
        let goal = catalog.goal("async").expect("goal");
        let with_ownership = profile(&[(1, Level::Working)]);
        let covered = gap(&with_ownership, goal, &catalog).expect("gap");
        // Ownership is met, so only borrowing (unmet hard prereq) and async remain.
        assert_eq!(ids(&covered), vec![2, 3]);

        let removed = profile(&[]);
        let open = gap(&removed, goal, &catalog).expect("gap");
        assert_eq!(ids(&open), vec![1, 2, 3]);
        assert_ne!(covered, open);
    }

    #[test]
    fn a_met_prerequisite_is_not_part_of_the_gap() {
        let catalog = catalog();
        let goal = catalog.goal("async").expect("goal");
        let profile = profile(&[(1, Level::Fluent), (2, Level::Working)]);
        let gap = gap(&profile, goal, &catalog).expect("gap");
        assert_eq!(ids(&gap), vec![3]);
    }

    #[test]
    fn a_soft_prerequisite_does_not_enter_the_gap() {
        let catalog = catalog();
        let goal = catalog.goal("async").expect("goal");
        // Borrowing is met, so ownership is only a soft prerequisite of async.
        let profile = profile(&[(2, Level::Working)]);
        let gap = gap(&profile, goal, &catalog).expect("gap");
        assert_eq!(ids(&gap), vec![3]);
    }
}
