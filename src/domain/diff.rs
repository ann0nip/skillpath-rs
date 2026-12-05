//! Semantic diff of two plans. Positive movement is later in the plan.

use super::plan::Plan;
use super::types::{Action, SkillId};
use std::collections::BTreeMap;

/// One change, in plan terms rather than as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepChange {
    Added {
        skill_id: SkillId,
        action: Action,
        minutes: u16,
    },
    Removed {
        skill_id: SkillId,
        action: Action,
        minutes: u16,
    },
    /// `places` is the new index minus the old index. Positive means later.
    Moved { skill_id: SkillId, places: i32 },
    ActionChanged {
        skill_id: SkillId,
        from: Action,
        to: Action,
        minutes_delta: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanDiff {
    pub changes: Vec<StepChange>,
    /// New total minus old total, in minutes.
    pub total_minutes_delta: i64,
    /// New ETA minus old ETA, in calendar days.
    pub eta_delta_days: i64,
}

/// Describes `after` relative to `before`.
pub fn diff(before: &Plan, after: &Plan) -> PlanDiff {
    let old_at: BTreeMap<SkillId, usize> = before
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| (step.skill_id, index))
        .collect();
    let new_at: BTreeMap<SkillId, usize> = after
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| (step.skill_id, index))
        .collect();

    let mut changes = Vec::new();
    for (index, step) in before.steps.iter().enumerate() {
        let Some(new_index) = new_at.get(&step.skill_id).copied() else {
            changes.push(StepChange::Removed {
                skill_id: step.skill_id,
                action: step.action,
                minutes: step.minutes,
            });
            continue;
        };
        let Some(new_step) = after.steps.get(new_index) else {
            continue;
        };
        if step.action != new_step.action {
            changes.push(StepChange::ActionChanged {
                skill_id: step.skill_id,
                from: step.action,
                to: new_step.action,
                minutes_delta: i32::from(new_step.minutes) - i32::from(step.minutes),
            });
        }
        let places = index_delta(new_index, index);
        if places != 0 {
            changes.push(StepChange::Moved {
                skill_id: step.skill_id,
                places,
            });
        }
    }
    for step in &after.steps {
        if !old_at.contains_key(&step.skill_id) {
            changes.push(StepChange::Added {
                skill_id: step.skill_id,
                action: step.action,
                minutes: step.minutes,
            });
        }
    }

    PlanDiff {
        changes,
        total_minutes_delta: i64::from(after.total_minutes) - i64::from(before.total_minutes),
        eta_delta_days: after.eta.signed_duration_since(before.eta).num_days(),
    }
}

fn index_delta(new_index: usize, old_index: usize) -> i32 {
    let new_index = i32::try_from(new_index).unwrap_or(i32::MAX);
    let old_index = i32::try_from(old_index).unwrap_or(i32::MAX);
    new_index.saturating_sub(old_index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::plan::{Block, Plan, Step};
    use crate::domain::types::Action;
    use chrono::NaiveDate;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("date")
    }

    fn step(id: u32, action: Action, minutes: u16) -> Step {
        Step {
            skill_id: SkillId(id),
            action,
            reason: "because".to_string(),
            minutes,
            blocks: vec![Block {
                part: 1,
                parts: 1,
                minutes,
            }],
            done: false,
        }
    }

    fn make_plan(steps: Vec<Step>, total: u32, eta: NaiveDate) -> Plan {
        Plan {
            steps,
            total_minutes: total,
            remaining_minutes: total,
            anchor: date(2026, 12, 7),
            eta,
        }
    }

    #[test]
    fn diff_reports_added_removed_and_moved_steps() {
        let before = make_plan(
            vec![
                step(1, Action::Learn, 40),
                step(2, Action::Learn, 40),
                step(3, Action::Learn, 40),
            ],
            120,
            date(2026, 12, 9),
        );
        let after = make_plan(
            vec![
                step(3, Action::Learn, 40),
                step(1, Action::Learn, 40),
                step(4, Action::Review, 20),
            ],
            100,
            date(2026, 12, 11),
        );
        let delta = diff(&before, &after);
        assert_eq!(
            delta.changes,
            vec![
                StepChange::Moved {
                    skill_id: SkillId(1),
                    places: 1,
                },
                StepChange::Removed {
                    skill_id: SkillId(2),
                    action: Action::Learn,
                    minutes: 40,
                },
                StepChange::Moved {
                    skill_id: SkillId(3),
                    places: -2,
                },
                StepChange::Added {
                    skill_id: SkillId(4),
                    action: Action::Review,
                    minutes: 20,
                },
            ]
        );
        assert_eq!(delta.total_minutes_delta, -20);
        assert_eq!(delta.eta_delta_days, 2);
    }

    #[test]
    fn an_action_change_carries_the_minutes_delta() {
        let before = make_plan(
            vec![step(1, Action::Learn, 100), step(2, Action::Learn, 40)],
            140,
            date(2026, 12, 9),
        );
        let after = make_plan(
            vec![step(2, Action::Learn, 40), step(1, Action::Review, 75)],
            115,
            date(2026, 12, 8),
        );
        let delta = diff(&before, &after);
        assert_eq!(
            delta.changes,
            vec![
                StepChange::ActionChanged {
                    skill_id: SkillId(1),
                    from: Action::Learn,
                    to: Action::Review,
                    minutes_delta: -25,
                },
                StepChange::Moved {
                    skill_id: SkillId(1),
                    places: 1,
                },
                StepChange::Moved {
                    skill_id: SkillId(2),
                    places: -1,
                },
            ]
        );
        assert_eq!(delta.total_minutes_delta, -25);
        assert_eq!(delta.eta_delta_days, -1);
    }
}
