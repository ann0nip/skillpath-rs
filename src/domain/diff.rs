//! Semantic diff of two plans. Positive movement is later in the plan.

use super::plan::Plan;
use super::types::{Action, SkillId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One change, in plan terms rather than as text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// `places` is the new index minus the old index among steps both plans
    /// share. Inserts and removals do not count. Positive means later.
    Moved { skill_id: SkillId, places: i32 },
    ActionChanged {
        skill_id: SkillId,
        from: Action,
        to: Action,
        minutes_delta: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

    // A finished step is not part of the order. Leaving it in the shared
    // sequence makes the neighbour look moved when the two swap places.
    let mut finished = BTreeSet::new();
    for step in before.steps.iter().chain(after.steps.iter()) {
        if step.is_done() {
            finished.insert(step.skill_id);
        }
    }
    let shared_before: Vec<SkillId> = before
        .steps
        .iter()
        .map(|step| step.skill_id)
        .filter(|id| new_at.contains_key(id) && !finished.contains(id))
        .collect();
    let shared_after: Vec<SkillId> = after
        .steps
        .iter()
        .map(|step| step.skill_id)
        .filter(|id| old_at.contains_key(id) && !finished.contains(id))
        .collect();
    // A shift caused by an insert or by one real move is not itself a move.
    // Only steps outside one longest common subsequence of the shared order are.
    let stable: BTreeSet<SkillId> = longest_common_subsequence(&shared_before, &shared_after)
        .into_iter()
        .collect();
    let old_shared_at: BTreeMap<SkillId, usize> = shared_before
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();
    let new_shared_at: BTreeMap<SkillId, usize> = shared_after
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();

    let mut changes = Vec::new();
    for step in &before.steps {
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
        // A finished step can sort later after a goal change. That is not a move.
        if !stable.contains(&step.skill_id) && !step.is_done() && !new_step.is_done() {
            let Some(old_shared) = old_shared_at.get(&step.skill_id).copied() else {
                continue;
            };
            let Some(new_shared) = new_shared_at.get(&step.skill_id).copied() else {
                continue;
            };
            changes.push(StepChange::Moved {
                skill_id: step.skill_id,
                places: index_delta(new_shared, old_shared),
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

/// One LCS. On a tie, keeping the earlier step in `left` wins, so an inserted
/// step or a single relocation does not mark the steps that stayed in order.
fn longest_common_subsequence(left: &[SkillId], right: &[SkillId]) -> Vec<SkillId> {
    let rows = left.len();
    let cols = right.len();
    let mut lengths = vec![vec![0usize; cols + 1]; rows + 1];
    for i in 1..=rows {
        for j in 1..=cols {
            if left[i - 1] == right[j - 1] {
                lengths[i][j] = lengths[i - 1][j - 1] + 1;
            } else {
                lengths[i][j] = lengths[i - 1][j].max(lengths[i][j - 1]);
            }
        }
    }

    let mut matched = Vec::new();
    let mut i = rows;
    let mut j = cols;
    while i > 0 && j > 0 {
        if left[i - 1] == right[j - 1] && lengths[i][j] == lengths[i - 1][j - 1] + 1 {
            matched.push(left[i - 1]);
            i -= 1;
            j -= 1;
        } else if lengths[i - 1][j] >= lengths[i][j - 1] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    matched.reverse();
    matched
}

fn index_delta(new_index: usize, old_index: usize) -> i32 {
    let new_index = i32::try_from(new_index).unwrap_or(i32::MAX);
    let old_index = i32::try_from(old_index).unwrap_or(i32::MAX);
    new_index.saturating_sub(old_index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::plan::{Block, Plan, Reason, Step};
    use crate::domain::types::{Action, Origin};
    use chrono::NaiveDate;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("date")
    }

    fn step(id: u32, action: Action, minutes: u16) -> Step {
        Step {
            skill_id: SkillId(id),
            action,
            reason: Reason::Scratch,
            minutes,
            blocks: vec![Block {
                part: 1,
                parts: 1,
                minutes,
            }],
            done_blocks: 0,
            origin: Origin::Rules,
            kept_from_previous_goal: false,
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
                StepChange::Removed {
                    skill_id: SkillId(2),
                    action: Action::Learn,
                    minutes: 40,
                },
                StepChange::Moved {
                    skill_id: SkillId(3),
                    places: -1,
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
                    skill_id: SkillId(2),
                    places: -1,
                },
            ]
        );
        assert_eq!(delta.total_minutes_delta, -25);
        assert_eq!(delta.eta_delta_days, -1);
    }

    fn moved_count(delta: &PlanDiff) -> usize {
        delta
            .changes
            .iter()
            .filter(|change| matches!(change, StepChange::Moved { .. }))
            .count()
    }

    #[test]
    fn inserting_a_step_does_not_report_the_shift_as_moves() {
        let before = make_plan(
            vec![
                step(1, Action::Learn, 10),
                step(2, Action::Learn, 10),
                step(3, Action::Learn, 10),
                step(4, Action::Learn, 10),
            ],
            40,
            date(2026, 12, 8),
        );
        let after = make_plan(
            vec![
                step(0, Action::Learn, 10),
                step(1, Action::Learn, 10),
                step(2, Action::Learn, 10),
                step(3, Action::Learn, 10),
                step(4, Action::Learn, 10),
            ],
            50,
            date(2026, 12, 9),
        );
        assert_eq!(moved_count(&diff(&before, &after)), 0);
    }

    #[test]
    fn places_count_only_steps_both_plans_share() {
        let before = make_plan(
            vec![step(1, Action::Learn, 10), step(2, Action::Learn, 10)],
            20,
            date(2026, 12, 8),
        );
        let after = make_plan(
            vec![
                step(9, Action::Learn, 10),
                step(2, Action::Learn, 10),
                step(1, Action::Learn, 10),
            ],
            30,
            date(2026, 12, 9),
        );
        let delta = diff(&before, &after);
        assert_eq!(
            delta.changes,
            vec![
                StepChange::Moved {
                    skill_id: SkillId(2),
                    places: -1,
                },
                StepChange::Added {
                    skill_id: SkillId(9),
                    action: Action::Learn,
                    minutes: 10,
                },
            ]
        );
    }

    #[test]
    fn an_insert_does_not_shrink_a_real_move() {
        // Step 4 jumps from last to first among the shared steps. The new
        // leading step must not turn that jump of 3 into a jump of 2.
        let before = make_plan(
            vec![
                step(1, Action::Learn, 10),
                step(2, Action::Learn, 10),
                step(3, Action::Learn, 10),
                step(4, Action::Learn, 10),
            ],
            40,
            date(2026, 12, 8),
        );
        let after = make_plan(
            vec![
                step(0, Action::Learn, 10),
                step(4, Action::Learn, 10),
                step(1, Action::Learn, 10),
                step(2, Action::Learn, 10),
                step(3, Action::Learn, 10),
            ],
            50,
            date(2026, 12, 9),
        );
        let delta = diff(&before, &after);
        assert_eq!(
            delta.changes,
            vec![
                StepChange::Moved {
                    skill_id: SkillId(4),
                    places: -3,
                },
                StepChange::Added {
                    skill_id: SkillId(0),
                    action: Action::Learn,
                    minutes: 10,
                },
            ]
        );
    }

    #[test]
    fn moving_one_step_up_three_places_is_a_single_move() {
        let before = make_plan(
            vec![
                step(1, Action::Learn, 10),
                step(2, Action::Learn, 10),
                step(3, Action::Learn, 10),
                step(4, Action::Learn, 10),
            ],
            40,
            date(2026, 12, 8),
        );
        let after = make_plan(
            vec![
                step(4, Action::Learn, 10),
                step(1, Action::Learn, 10),
                step(2, Action::Learn, 10),
                step(3, Action::Learn, 10),
            ],
            40,
            date(2026, 12, 8),
        );
        let delta = diff(&before, &after);
        let moves: Vec<_> = delta
            .changes
            .iter()
            .filter(|change| matches!(change, StepChange::Moved { .. }))
            .collect();
        assert_eq!(moves.len(), 1);
        assert_eq!(
            moves[0],
            &StepChange::Moved {
                skill_id: SkillId(4),
                places: -3,
            }
        );
    }

    #[test]
    fn every_change_round_trips_through_json() {
        let delta = PlanDiff {
            changes: vec![
                StepChange::Added {
                    skill_id: SkillId(4),
                    action: Action::Review,
                    minutes: 20,
                },
                StepChange::Removed {
                    skill_id: SkillId(2),
                    action: Action::Learn,
                    minutes: 40,
                },
                StepChange::Moved {
                    skill_id: SkillId(3),
                    places: -1,
                },
                StepChange::ActionChanged {
                    skill_id: SkillId(1),
                    from: Action::Learn,
                    to: Action::Review,
                    minutes_delta: -25,
                },
            ],
            total_minutes_delta: -45,
            eta_delta_days: 2,
        };
        let json = serde_json::to_string(&delta).expect("serialize diff");
        let back: PlanDiff = serde_json::from_str(&json).expect("deserialize diff");
        assert_eq!(back, delta);
    }

    #[test]
    fn swapping_past_a_done_step_reports_no_moves() {
        let mut done = step(1, Action::Learn, 40);
        done.done_blocks = 1;
        let before = make_plan(
            vec![done.clone(), step(2, Action::Learn, 40)],
            80,
            date(2026, 12, 9),
        );
        let after = make_plan(
            vec![step(2, Action::Learn, 40), done],
            80,
            date(2026, 12, 9),
        );
        let delta = diff(&before, &after);
        assert_eq!(
            delta.changes,
            Vec::new(),
            "expected no moves, got {:?}",
            delta.changes
        );
    }
}
