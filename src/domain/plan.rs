//! Ordering, durations, and study blocks. No IO.

use super::catalog::Catalog;
use super::error::PlanError;
use super::gap::{Gap, GapItem};
use super::types::{Action, Availability, Level, Origin, Profile, SkillId, SkillMeta, Strength};
use chrono::{Datelike, NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;

/// Learn duration is the curated minutes, unchanged apart from rounding.
pub const LEARN_FACTOR_NUMERATOR: u32 = 1;
pub const LEARN_FACTOR_DENOMINATOR: u32 = 1;
/// A partial transfer trims a Learn step to three quarters of the curated minutes.
pub const PARTIAL_LEARN_FACTOR_NUMERATOR: u32 = 3;
pub const PARTIAL_LEARN_FACTOR_DENOMINATOR: u32 = 4;
/// Review duration is 35% of the curated minutes (7/20).
pub const REVIEW_FACTOR_NUMERATOR: u32 = 7;
pub const REVIEW_FACTOR_DENOMINATOR: u32 = 20;
pub const SKIP_MINUTES: u16 = 0;
/// Durations round up to this many minutes.
pub const DURATION_ROUND_MINUTES: u16 = 5;

/// Why a step has its action. The plan stores this; the UI renders it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reason {
    MetGoal,
    Fluent,
    Working,
    FullTransfer {
        from: SkillId,
        why: String,
    },
    PartialTransfer {
        from: SkillId,
        why: String,
    },
    Aware,
    Scratch,
    /// Prose from the advisor. The rules planner does not produce this.
    Advisor {
        text: String,
    },
}

/// The sentence a page shows for `reason`. Transfer text names the source skill.
pub fn render_reason(reason: &Reason, catalog: &Catalog) -> String {
    match reason {
        Reason::MetGoal => "Already at the level this goal needs.".to_string(),
        Reason::Fluent => "Already fluent.".to_string(),
        Reason::Working => "Already at a working level, so this is a review.".to_string(),
        Reason::FullTransfer { from, why } => using("Review, using", catalog, *from, why),
        Reason::PartialTransfer { from, why } => {
            using("Learn, with a head start from", catalog, *from, why)
        }
        Reason::Aware => "Awareness is not enough yet, so this is a full lesson.".to_string(),
        Reason::Scratch => "Learn from scratch.".to_string(),
        Reason::Advisor { text } => text.clone(),
    }
}

/// One slice of a step. `label` is "Part 1/3" and so on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub part: u16,
    pub parts: u16,
    pub minutes: u16,
}

impl Block {
    pub fn label(&self) -> String {
        format!("Part {}/{}", self.part, self.parts)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub skill_id: SkillId,
    pub action: Action,
    pub reason: Reason,
    pub minutes: u16,
    pub blocks: Vec<Block>,
    /// Leading blocks that are finished. The next block to study is `done_blocks + 1`.
    pub done_blocks: u16,
    /// Planned steps are [`Origin::Rules`]. A later advisor can mark its own.
    pub origin: Origin,
    /// The step stayed because an earlier goal had already been started.
    /// Older saved plans omit the field and load as `false`.
    #[serde(default)]
    pub kept_from_previous_goal: bool,
}

impl Step {
    /// True when every block is finished.
    pub fn is_done(&self) -> bool {
        match u16::try_from(self.blocks.len()) {
            Ok(parts) => self.done_blocks >= parts,
            Err(_) => false,
        }
    }

    fn unfinished_minutes(&self) -> u32 {
        self.blocks
            .iter()
            .skip(usize::from(self.done_blocks))
            .map(|block| u32::from(block.minutes))
            .sum()
    }
}

/// The next block to study. Skip steps are never returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextBlock<'a> {
    pub step: &'a Step,
    pub block: &'a Block,
}

pub fn next_block(plan: &Plan) -> Option<NextBlock<'_>> {
    for step in &plan.steps {
        if step.action == Action::Skip || step.is_done() {
            continue;
        }
        if let Some(block) = step.blocks.get(usize::from(step.done_blocks)) {
            return Some(NextBlock { step, block });
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub total_minutes: u32,
    pub remaining_minutes: u32,
    pub anchor: NaiveDate,
    /// The day the remaining work finishes, given the availability.
    pub eta: NaiveDate,
}

struct Choice {
    action: Action,
    partial: bool,
    reason: Reason,
}

/// Scales `base_minutes` by the action's factor and rounds up to [`DURATION_ROUND_MINUTES`].
pub fn duration_minutes(action: Action, base_minutes: u16, partial_transfer: bool) -> u16 {
    match action {
        Action::Skip => SKIP_MINUTES,
        Action::Review => scale(
            base_minutes,
            REVIEW_FACTOR_NUMERATOR,
            REVIEW_FACTOR_DENOMINATOR,
        ),
        Action::Learn if partial_transfer => scale(
            base_minutes,
            PARTIAL_LEARN_FACTOR_NUMERATOR,
            PARTIAL_LEARN_FACTOR_DENOMINATOR,
        ),
        Action::Learn => scale(
            base_minutes,
            LEARN_FACTOR_NUMERATOR,
            LEARN_FACTOR_DENOMINATOR,
        ),
    }
}

fn scale(minutes: u16, numerator: u32, denominator: u32) -> u16 {
    let scaled = u32::from(minutes) * numerator;
    let scaled = scaled.div_ceil(denominator);
    let round = u32::from(DURATION_ROUND_MINUTES);
    let rounded = scaled.div_ceil(round) * round;
    u16::try_from(rounded).unwrap_or(u16::MAX)
}

/// Splits a step into blocks of at most `block_minutes`. A step always has one block.
///
/// `block_minutes` is already the smaller of the configured length and the
/// minutes available in a study day.
pub fn blocks(minutes: u16, block_minutes: NonZeroU16) -> Vec<Block> {
    let size = block_minutes.get();
    if minutes == 0 {
        return vec![Block {
            part: 1,
            parts: 1,
            minutes: 0,
        }];
    }
    let parts = minutes.div_ceil(size);
    let mut left = minutes;
    let mut out = Vec::with_capacity(usize::from(parts));
    for part in 1..=parts {
        let take = left.min(size);
        out.push(Block {
            part,
            parts,
            minutes: take,
        });
        left = left.saturating_sub(take);
    }
    out
}

/// Builds the learning path for a goal: the gap, plus every goal skill already
/// at the required level, shown as a zero-minute skip.
pub fn plan_goal(
    profile: &Profile,
    goal: &super::types::Goal,
    catalog: &Catalog,
    block_minutes: NonZeroU16,
    anchor: NaiveDate,
) -> Result<Plan, PlanError> {
    let gap = super::gap::skills_to_plan(profile, goal, catalog)?;
    plan(&gap, profile, catalog, block_minutes, anchor)
}

/// Orders `gap` and assigns an action, a duration, and blocks to each skill.
///
/// `block_minutes` is the configured `SKILLPATH_BLOCK_MINUTES`. The anchor is
/// the first day the schedule may use. Study days are Monday-first: 5 means
/// Monday through Friday.
pub fn plan(
    gap: &Gap,
    profile: &Profile,
    catalog: &Catalog,
    block_minutes: NonZeroU16,
    anchor: NaiveDate,
) -> Result<Plan, PlanError> {
    let block_minutes = capped_block(block_minutes, &profile.availability)?;
    let order = ordered(&gap.skills, catalog)?;
    let mut steps = Vec::with_capacity(order.len());
    for id in order {
        let Some(item) = gap.skills.iter().find(|item| item.skill_id == id) else {
            return Err(PlanError::UnknownSkill(id));
        };
        let Some(meta) = catalog.meta(id) else {
            return Err(PlanError::UnknownSkill(id));
        };
        let choice = choose(item, meta, profile);
        let minutes = duration_minutes(choice.action, meta.minutes, choice.partial);
        steps.push(Step {
            skill_id: id,
            action: choice.action,
            reason: choice.reason,
            minutes,
            blocks: blocks(minutes, block_minutes),
            done_blocks: 0,
            origin: Origin::Rules,
            kept_from_previous_goal: false,
        });
    }
    finalize(steps, anchor, &profile.availability)
}

pub(crate) fn finalize(
    steps: Vec<Step>,
    anchor: NaiveDate,
    availability: &Availability,
) -> Result<Plan, PlanError> {
    validate_availability(availability)?;
    let total_minutes = steps.iter().map(|step| u32::from(step.minutes)).sum();
    let remaining_minutes = steps.iter().map(Step::unfinished_minutes).sum();
    let eta = finish_on(anchor, remaining_minutes, availability)?;
    Ok(Plan {
        steps,
        total_minutes,
        remaining_minutes,
        anchor,
        eta,
    })
}

/// No block is longer than the configured length or the minutes in a study day.
pub(crate) fn capped_block(
    configured: NonZeroU16,
    availability: &Availability,
) -> Result<NonZeroU16, PlanError> {
    validate_availability(availability)?;
    let size = configured.get().min(availability.minutes_per_day);
    NonZeroU16::new(size).ok_or(PlanError::NoDailyMinutes)
}

pub(crate) fn validate_availability(availability: &Availability) -> Result<(), PlanError> {
    if availability.minutes_per_day == 0 {
        return Err(PlanError::NoDailyMinutes);
    }
    if !(1..=7).contains(&availability.days_per_week) {
        return Err(PlanError::BadDaysPerWeek);
    }
    Ok(())
}

/// The day `remaining` minutes are finished, starting at `anchor` inclusive.
pub(crate) fn finish_on(
    anchor: NaiveDate,
    remaining: u32,
    availability: &Availability,
) -> Result<NaiveDate, PlanError> {
    validate_availability(availability)?;
    if remaining == 0 {
        return Ok(anchor);
    }
    let mut left = remaining;
    let mut date = anchor;
    for _ in 0..200_000 {
        if is_study_day(date, availability.days_per_week) {
            let day = u32::from(availability.minutes_per_day);
            if left <= day {
                return Ok(date);
            }
            left -= day;
        }
        date = next_day(date)?;
    }
    Err(PlanError::DateOverflow)
}

/// The next study day strictly after `day`.
pub(crate) fn next_study_day_after(
    day: NaiveDate,
    days_per_week: u8,
) -> Result<NaiveDate, PlanError> {
    if !(1..=7).contains(&days_per_week) {
        return Err(PlanError::BadDaysPerWeek);
    }
    let mut date = next_day(day)?;
    for _ in 0..7 {
        if is_study_day(date, days_per_week) {
            return Ok(date);
        }
        date = next_day(date)?;
    }
    Err(PlanError::BadDaysPerWeek)
}

/// Study days strictly after `last_activity` and strictly before `today`.
pub fn study_days_missed(
    last_activity: NaiveDate,
    today: NaiveDate,
    days_per_week: u8,
) -> Result<u32, PlanError> {
    if !(1..=7).contains(&days_per_week) {
        return Err(PlanError::BadDaysPerWeek);
    }
    if today <= last_activity {
        return Ok(0);
    }
    let mut count = 0;
    let mut date = next_day(last_activity)?;
    while date < today {
        if is_study_day(date, days_per_week) {
            count += 1;
        }
        date = next_day(date)?;
    }
    Ok(count)
}

/// Monday-first. `days_per_week` of 5 is Monday through Friday.
pub fn is_study_day(date: NaiveDate, days_per_week: u8) -> bool {
    date.weekday().num_days_from_monday() < u32::from(days_per_week)
}

fn next_day(date: NaiveDate) -> Result<NaiveDate, PlanError> {
    let Some(one) = TimeDelta::try_days(1) else {
        return Err(PlanError::DateOverflow);
    };
    date.checked_add_signed(one).ok_or(PlanError::DateOverflow)
}

fn choose(item: &GapItem, meta: &SkillMeta, profile: &Profile) -> Choice {
    let full = meta.transfers_from.iter().find(|transfer| {
        transfer.strength == Strength::Full && profile.level(transfer.from).is_known()
    });
    let partial = meta.transfers_from.iter().find(|transfer| {
        transfer.strength == Strength::Partial && profile.level(transfer.from).is_known()
    });

    if item
        .required
        .is_some_and(|required| item.current >= required)
    {
        return Choice {
            action: Action::Skip,
            partial: false,
            reason: Reason::MetGoal,
        };
    }
    if item.current == Level::Fluent {
        return Choice {
            action: Action::Skip,
            partial: false,
            reason: Reason::Fluent,
        };
    }
    if item.current >= Level::Working || full.is_some() {
        let reason = if let Some(transfer) = full {
            Reason::FullTransfer {
                from: transfer.from,
                why: transfer.why.clone(),
            }
        } else {
            Reason::Working
        };
        return Choice {
            action: Action::Review,
            partial: false,
            reason,
        };
    }
    if let Some(transfer) = partial {
        return Choice {
            action: Action::Learn,
            partial: true,
            reason: Reason::PartialTransfer {
                from: transfer.from,
                why: transfer.why.clone(),
            },
        };
    }
    let reason = if item.current == Level::Aware {
        Reason::Aware
    } else {
        Reason::Scratch
    };
    Choice {
        action: Action::Learn,
        partial: false,
        reason,
    }
}

fn using(prefix: &str, catalog: &Catalog, from: SkillId, why: &str) -> String {
    let name = catalog.skill_name(from).unwrap_or("a known skill");
    let why = why.trim().trim_end_matches('.');
    format!("{prefix} {name}: {why}.")
}

fn ordered(items: &[GapItem], catalog: &Catalog) -> Result<Vec<SkillId>, PlanError> {
    let ids: BTreeSet<SkillId> = items.iter().map(|item| item.skill_id).collect();
    let mut indegree: BTreeMap<SkillId, usize> = ids.iter().map(|id| (*id, 0)).collect();
    let mut dependents: BTreeMap<SkillId, Vec<SkillId>> = BTreeMap::new();
    for id in &ids {
        for prereq in catalog.hard_prereqs(*id) {
            if !ids.contains(&prereq) {
                continue;
            }
            if let Some(count) = indegree.get_mut(id) {
                *count += 1;
            }
            dependents.entry(prereq).or_default().push(*id);
        }
    }

    let mut ready = BTreeSet::new();
    for item in items {
        if indegree.get(&item.skill_id).copied().unwrap_or(0) == 0 {
            ready.insert(sort_key(item, catalog));
        }
    }

    let mut out = Vec::with_capacity(ids.len());
    while let Some(key) = ready.pop_first() {
        let id = SkillId(key.2);
        out.push(id);
        let Some(deps) = dependents.get(&id) else {
            continue;
        };
        for dep in deps {
            let Some(count) = indegree.get_mut(dep) else {
                continue;
            };
            *count = count.saturating_sub(1);
            if *count == 0 {
                if let Some(item) = items.iter().find(|item| item.skill_id == *dep) {
                    ready.insert(sort_key(item, catalog));
                }
            }
        }
    }

    if out.len() != ids.len() {
        let stuck = ids
            .iter()
            .find(|id| !out.contains(id))
            .or_else(|| ids.iter().next())
            .copied();
        if let Some(stuck) = stuck {
            return Err(PlanError::CyclicPrerequisites(stuck));
        }
    }
    Ok(out)
}

/// Goal priority, then parent id so siblings stay together, then skill id.
fn sort_key(item: &GapItem, catalog: &Catalog) -> (usize, u32, u32) {
    let parent = catalog
        .parent(item.skill_id)
        .map(|id| id.0)
        .unwrap_or(u32::MAX);
    (item.goal_priority, parent, item.skill_id.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::domain::catalog::Catalog;
    use crate::domain::gap::skills_to_plan;
    use crate::domain::types::{Availability, Goal, GoalId, Origin, Profile, ProfileSkill};
    use chrono::Weekday;
    use std::collections::HashMap;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("date")
    }

    fn profile(skills: &[(u32, Level)], minutes: u16, days: u8) -> Profile {
        Profile {
            skills: skills
                .iter()
                .map(|(id, level)| ProfileSkill {
                    skill_id: SkillId(*id),
                    level: *level,
                    years: None,
                    origin: Origin::Rules,
                })
                .collect(),
            availability: Availability {
                minutes_per_day: minutes,
                days_per_week: days,
                target_date: None,
            },
            goal_id: GoalId::new("g"),
        }
    }

    fn planned(
        skills_json: &str,
        meta_json: &str,
        goals_json: &str,
        goal_id: &str,
        learner: &Profile,
        block: u16,
        anchor: NaiveDate,
    ) -> (Catalog, Plan) {
        let catalog = Catalog::from_strs(skills_json, meta_json, goals_json).expect("catalog");
        let goal = catalog.goal(goal_id).expect(goal_id);
        let gap = skills_to_plan(learner, goal, &catalog).expect("gap");
        let block_minutes = NonZeroU16::new(block).expect("block");
        let plan = plan(&gap, learner, &catalog, block_minutes, anchor).expect("plan");
        (catalog, plan)
    }

    fn assert_hard_order(plan: &Plan, catalog: &Catalog) {
        let position: HashMap<SkillId, usize> = plan
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| (step.skill_id, index))
            .collect();
        for step in &plan.steps {
            for prereq in catalog.hard_prereqs(step.skill_id) {
                if let Some(earlier) = position.get(&prereq) {
                    assert!(
                        *earlier < position[&step.skill_id],
                        "skill {} is before its hard prerequisite {}",
                        step.skill_id,
                        prereq
                    );
                }
            }
        }
    }

    fn assert_blocks_fit(plan: &Plan, limit: u16) {
        for step in &plan.steps {
            assert!(!step.blocks.is_empty(), "a step has at least one block");
            let sum: u16 = step.blocks.iter().map(|block| block.minutes).sum();
            assert_eq!(sum, step.minutes);
            for block in &step.blocks {
                assert!(block.minutes <= limit);
            }
        }
    }

    #[test]
    fn durations_follow_the_named_factors_and_round_up() {
        assert_eq!(duration_minutes(Action::Learn, 60, false), 60);
        assert_eq!(duration_minutes(Action::Learn, 12, false), 15);
        assert_eq!(duration_minutes(Action::Learn, 60, true), 45);
        assert_eq!(duration_minutes(Action::Learn, 10, true), 10);
        assert_eq!(duration_minutes(Action::Review, 60, false), 25);
        assert_eq!(duration_minutes(Action::Review, 10, false), 5);
        assert_eq!(duration_minutes(Action::Review, 80, false), 30);
        assert_eq!(duration_minutes(Action::Skip, 80, true), SKIP_MINUTES);
    }

    #[test]
    fn plan_order_respects_hard_prerequisites() {
        let (catalog, plan) = planned(
            r#"[
                {"id":1,"name":"Later","parent_id":null},
                {"id":3,"name":"First","parent_id":null}
            ]"#,
            r#"[
                {"id":1,"minutes":30,"requires":[{"id":3,"kind":"hard"}],"transfers_from":[]},
                {"id":3,"minutes":30,"requires":[],"transfers_from":[]}
            ]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":1,"level":"working"}]}]"#,
            "g",
            &profile(&[], 60, 5),
            20,
            date(2026, 12, 7),
        );
        assert_eq!(
            plan.steps
                .iter()
                .map(|step| step.skill_id.0)
                .collect::<Vec<_>>(),
            vec![3, 1]
        );
        assert_hard_order(&plan, &catalog);
    }

    #[test]
    fn ties_break_by_goal_priority_then_parent_then_id() {
        let priority = planned(
            r#"[
                {"id":2,"name":"Low parent","parent_id":10},
                {"id":4,"name":"High parent","parent_id":20},
                {"id":10,"name":"P","parent_id":null},
                {"id":20,"name":"Q","parent_id":null}
            ]"#,
            r#"[
                {"id":2,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":4,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":10,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":20,"minutes":30,"requires":[],"transfers_from":[]}
            ]"#,
            r#"[{"id":"g","name":"G","required":[
                {"skill_id":4,"level":"working"},
                {"skill_id":2,"level":"working"}
            ]}]"#,
            "g",
            &profile(&[], 60, 5),
            20,
            date(2026, 12, 7),
        );
        // 10 and 20 are parents, not targets, and they are met as... they have no
        // requirement and are not prereqs, so they are not in the plan.
        // Skill 4 is listed first, so it wins over skill 2 despite the higher parent id.
        let ids: Vec<u32> = priority
            .1
            .steps
            .iter()
            .map(|step| step.skill_id.0)
            .collect();
        assert_eq!(ids, vec![4, 2]);

        let cluster = planned(
            r#"[
                {"id":2,"name":"A","parent_id":10},
                {"id":3,"name":"B","parent_id":10},
                {"id":4,"name":"C","parent_id":20},
                {"id":5,"name":"Goal","parent_id":null},
                {"id":10,"name":"P","parent_id":null},
                {"id":20,"name":"Q","parent_id":null}
            ]"#,
            r#"[
                {"id":2,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":3,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":4,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":5,"minutes":30,"requires":[
                    {"id":2,"kind":"hard"},
                    {"id":3,"kind":"hard"},
                    {"id":4,"kind":"hard"}
                ],"transfers_from":[]},
                {"id":10,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":20,"minutes":30,"requires":[],"transfers_from":[]}
            ]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":5,"level":"fluent"}]}]"#,
            "g",
            &profile(&[], 60, 5),
            20,
            date(2026, 12, 7),
        );
        let ids: Vec<u32> = cluster.1.steps.iter().map(|step| step.skill_id.0).collect();
        // Same inherited priority. Parent 10 clusters 2 then 3, then parent 20, then the goal.
        assert_eq!(ids, vec![2, 3, 4, 5]);
        assert_hard_order(&cluster.1, &cluster.0);
    }

    #[test]
    fn a_soft_prerequisite_does_not_change_order() {
        let (_, plan) = planned(
            r#"[
                {"id":1,"name":"A","parent_id":null},
                {"id":2,"name":"B","parent_id":null}
            ]"#,
            r#"[
                {"id":1,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":2,"minutes":30,"requires":[{"id":1,"kind":"soft"}],"transfers_from":[]}
            ]"#,
            r#"[{"id":"g","name":"G","required":[
                {"skill_id":2,"level":"working"},
                {"skill_id":1,"level":"working"}
            ]}]"#,
            "g",
            &profile(&[], 60, 5),
            20,
            date(2026, 12, 7),
        );
        let ids: Vec<u32> = plan.steps.iter().map(|step| step.skill_id.0).collect();
        assert_eq!(ids, vec![2, 1]);
    }

    #[test]
    fn no_block_is_longer_than_n_and_the_total_is_the_sum() {
        let (_, plan) = planned(
            r#"[{"id":1,"name":"Long","parent_id":null}]"#,
            r#"[{"id":1,"minutes":50,"requires":[],"transfers_from":[]}]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":1,"level":"working"}]}]"#,
            "g",
            &profile(&[], 60, 5),
            20,
            date(2026, 12, 7),
        );
        assert_eq!(plan.steps.len(), 1);
        let step = &plan.steps[0];
        assert_eq!(
            step.blocks
                .iter()
                .map(|block| (block.label(), block.minutes))
                .collect::<Vec<_>>(),
            vec![
                ("Part 1/3".to_string(), 20),
                ("Part 2/3".to_string(), 20),
                ("Part 3/3".to_string(), 10),
            ]
        );
        assert_blocks_fit(&plan, 20);
        let sum: u32 = plan.steps.iter().map(|step| u32::from(step.minutes)).sum();
        assert_eq!(plan.total_minutes, sum);
        assert_eq!(plan.remaining_minutes, sum);
    }

    #[test]
    fn a_short_day_caps_each_block() {
        let (_, plan) = planned(
            r#"[{"id":1,"name":"Long","parent_id":null}]"#,
            r#"[{"id":1,"minutes":50,"requires":[],"transfers_from":[]}]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":1,"level":"working"}]}]"#,
            "g",
            &profile(&[], 15, 5),
            20,
            date(2026, 12, 7),
        );
        let minutes: Vec<u16> = plan.steps[0]
            .blocks
            .iter()
            .map(|block| block.minutes)
            .collect();
        assert_eq!(minutes, vec![15, 15, 15, 5]);
        assert!(minutes.iter().all(|minutes| *minutes <= 15));
    }

    #[test]
    fn blocks_follow_the_configured_length() {
        let config = Config::from_lookup(|_| None).expect("defaults");
        assert_eq!(config.block_minutes.get(), 20);
        let split = blocks(50, config.block_minutes);
        assert!(split.iter().all(|block| block.minutes <= 20));
        assert_eq!(
            split
                .iter()
                .map(|block| u32::from(block.minutes))
                .sum::<u32>(),
            50
        );
    }

    #[test]
    fn skip_steps_take_zero_minutes_and_have_a_reason() {
        let (_, plan) = planned(
            r#"[{"id":1,"name":"Known","parent_id":null},{"id":2,"name":"New","parent_id":null}]"#,
            r#"[
                {"id":1,"minutes":80,"requires":[],"transfers_from":[]},
                {"id":2,"minutes":40,"requires":[],"transfers_from":[]}
            ]"#,
            r#"[{"id":"g","name":"G","required":[
                {"skill_id":1,"level":"fluent"},
                {"skill_id":2,"level":"working"}
            ]}]"#,
            "g",
            &profile(&[(1, Level::Fluent)], 60, 5),
            20,
            date(2026, 12, 7),
        );
        let skip = plan
            .steps
            .iter()
            .find(|step| step.skill_id == SkillId(1))
            .expect("fluent target");
        assert_eq!(skip.action, Action::Skip);
        assert_eq!(skip.minutes, 0);
        assert_eq!(skip.reason, Reason::MetGoal);
        assert_eq!(skip.blocks.len(), 1);
        assert_eq!(skip.blocks[0].minutes, 0);
        assert_blocks_fit(&plan, 20);
        let sum: u32 = plan.steps.iter().map(|step| u32::from(step.minutes)).sum();
        assert_eq!(plan.total_minutes, sum);
    }

    #[test]
    fn planned_steps_come_from_the_rules() {
        let (_, plan) = planned(
            r#"[{"id":1,"name":"A","parent_id":null}]"#,
            r#"[{"id":1,"minutes":30,"requires":[],"transfers_from":[]}]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":1,"level":"working"}]}]"#,
            "g",
            &profile(&[], 60, 5),
            20,
            date(2026, 12, 7),
        );
        assert!(plan.steps.iter().all(|step| step.origin == Origin::Rules));
    }

    #[test]
    fn next_block_skips_skip_steps() {
        let (_, plan) = planned(
            r#"[
                {"id":1,"name":"Known","parent_id":null},
                {"id":2,"name":"New","parent_id":null}
            ]"#,
            r#"[
                {"id":1,"minutes":40,"requires":[],"transfers_from":[]},
                {"id":2,"minutes":40,"requires":[{"id":1,"kind":"hard"}],"transfers_from":[]}
            ]"#,
            r#"[{"id":"g","name":"G","required":[
                {"skill_id":1,"level":"working"},
                {"skill_id":2,"level":"working"}
            ]}]"#,
            "g",
            &profile(&[(1, Level::Working)], 60, 5),
            20,
            date(2026, 12, 7),
        );
        assert_eq!(plan.steps[0].skill_id, SkillId(1));
        assert_eq!(plan.steps[0].action, Action::Skip);
        let next = next_block(&plan).expect("a block remains");
        assert_ne!(next.step.action, Action::Skip);
        assert_eq!(next.step.skill_id, SkillId(2));
        assert_eq!(next.block.part, 1);
    }

    #[test]
    fn a_met_goal_skill_is_a_skip_below_fluent() {
        let (catalog, plan) = planned(
            r#"[{"id":1,"name":"Aware","parent_id":null}]"#,
            r#"[{"id":1,"minutes":80,"requires":[],"transfers_from":[]}]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":1,"level":"aware"}]}]"#,
            "g",
            &profile(&[(1, Level::Aware)], 60, 5),
            20,
            date(2026, 12, 7),
        );
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].action, Action::Skip);
        assert_eq!(plan.steps[0].minutes, 0);
        assert_eq!(plan.steps[0].reason, Reason::MetGoal);
        assert_eq!(
            render_reason(&plan.steps[0].reason, &catalog),
            "Already at the level this goal needs."
        );
        assert_eq!(plan.total_minutes, 0);
    }

    #[test]
    fn a_goal_skill_already_at_the_required_level_is_a_skip() {
        let catalog = Catalog::from_embedded().expect("catalog");
        let goal = catalog.goal("rust-web").expect("rust-web");
        let learner = profile(&[(2009, Level::Working)], 60, 5);
        let inputs = skills_to_plan(&learner, goal, &catalog).expect("gap");
        let block = NonZeroU16::new(20).expect("block");
        let built = plan(&inputs, &learner, &catalog, block, date(2026, 12, 7)).expect("plan");
        let serde_step = built
            .steps
            .iter()
            .find(|step| step.skill_id == SkillId(2009))
            .expect("serde");
        assert_eq!(serde_step.action, Action::Skip);
        assert_eq!(serde_step.minutes, 0);
        assert_eq!(serde_step.reason, Reason::MetGoal);
        assert_eq!(
            render_reason(&serde_step.reason, &catalog),
            "Already at the level this goal needs."
        );
        let strict = crate::domain::gap::gap(&learner, goal, &catalog).expect("strict gap");
        assert!(strict
            .skills
            .iter()
            .all(|item| item.skill_id != SkillId(2009)));
    }

    #[test]
    fn transfers_choose_review_or_a_shorter_learn() {
        let meta = r#"[
            {"id":10,"minutes":30,"requires":[],"transfers_from":[]},
            {"id":11,"minutes":60,"requires":[],"transfers_from":[
                {"from":10,"strength":"full","why":"The control flow already matches."}
            ]},
            {"id":12,"minutes":60,"requires":[],"transfers_from":[
                {"from":10,"strength":"partial","why":"Only the shape carries over."}
            ]},
            {"id":13,"minutes":60,"requires":[],"transfers_from":[
                {"from":10,"strength":"partial","why":"Only the shape carries over."}
            ]}
        ]"#;
        let skills = r#"[
            {"id":10,"name":"Home","parent_id":null},
            {"id":11,"name":"Full","parent_id":null},
            {"id":12,"name":"Partial","parent_id":null},
            {"id":13,"name":"Working","parent_id":null}
        ]"#;
        let goals = r#"[{"id":"g","name":"G","required":[
            {"skill_id":11,"level":"working"},
            {"skill_id":12,"level":"working"},
            {"skill_id":13,"level":"fluent"}
        ]}]"#;
        let (catalog, plan) = planned(
            skills,
            meta,
            goals,
            "g",
            &profile(&[(10, Level::Working), (13, Level::Working)], 60, 5),
            20,
            date(2026, 12, 7),
        );
        let step = |id: u32| {
            plan.steps
                .iter()
                .find(|step| step.skill_id == SkillId(id))
                .unwrap_or_else(|| panic!("missing {id}"))
        };
        let full = step(11);
        assert_eq!(full.action, Action::Review);
        assert_eq!(full.minutes, 25);
        let full_reason = render_reason(&full.reason, &catalog);
        assert!(matches!(full.reason, Reason::FullTransfer { .. }));
        assert!(full_reason.contains("The control flow already matches"));
        assert!(full_reason.contains("Home"));

        let partial = step(12);
        assert_eq!(partial.action, Action::Learn);
        assert_eq!(partial.minutes, 45);
        assert!(render_reason(&partial.reason, &catalog).contains("Only the shape carries over"));

        // Working wins over a partial transfer: review at 35%, not a 75% learn.
        let working = step(13);
        assert_eq!(working.action, Action::Review);
        assert_eq!(working.minutes, 25);
    }

    #[test]
    fn an_unproven_transfer_source_does_not_shorten_the_step() {
        let (catalog, plan) = planned(
            r#"[{"id":10,"name":"Home","parent_id":null},{"id":12,"name":"Partial","parent_id":null}]"#,
            r#"[
                {"id":10,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":12,"minutes":60,"requires":[],"transfers_from":[
                    {"from":10,"strength":"partial","why":"Only the shape carries over."}
                ]}
            ]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":12,"level":"working"}]}]"#,
            "g",
            &profile(&[(10, Level::Aware)], 60, 5),
            20,
            date(2026, 12, 7),
        );
        assert_eq!(plan.steps[0].action, Action::Learn);
        assert_eq!(plan.steps[0].minutes, 60);
        assert_eq!(plan.steps[0].reason, Reason::Scratch);
        assert_eq!(
            render_reason(&plan.steps[0].reason, &catalog),
            "Learn from scratch."
        );
    }

    #[test]
    fn the_demo_path_is_stable_for_a_typescript_developer() {
        let catalog = Catalog::from_embedded().expect("catalog");
        let goal: &Goal = catalog.goal("rust-backend").expect("demo goal");
        let learner = profile(
            &[
                (26, Level::Working),
                (33, Level::Working),
                (49, Level::Working),
                (256, Level::Working),
                (452, Level::Working),
            ],
            60,
            5,
        );
        let monday = date(2026, 12, 7);
        assert_eq!(monday.weekday(), Weekday::Mon);
        let inputs = skills_to_plan(&learner, goal, &catalog).expect("gap");
        let block = NonZeroU16::new(20).expect("block");
        let built = plan(&inputs, &learner, &catalog, block, monday).expect("plan");
        let again = plan(&inputs, &learner, &catalog, block, monday).expect("plan");
        assert_eq!(built, again);
        let plan = built;

        let ids: Vec<u32> = plan.steps.iter().map(|step| step.skill_id.0).collect();
        assert_eq!(
            ids,
            vec![2000, 2001, 2002, 2003, 2004, 2005, 2006, 2007, 2009, 2008, 2010]
        );
        assert_hard_order(&plan, &catalog);
        assert_blocks_fit(&plan, 20);

        let minutes: Vec<(u32, Action, u16)> = plan
            .steps
            .iter()
            .map(|step| (step.skill_id.0, step.action, step.minutes))
            .collect();
        assert_eq!(
            minutes,
            vec![
                (2000, Action::Learn, 30),
                (2001, Action::Learn, 120),
                (2002, Action::Learn, 90),
                (2003, Action::Learn, 90),
                (2004, Action::Learn, 45),
                (2005, Action::Learn, 45),
                (2006, Action::Review, 30),
                (2007, Action::Learn, 60),
                (2009, Action::Learn, 45),
                (2008, Action::Learn, 75),
                (2010, Action::Learn, 30),
            ]
        );
        let async_step = &plan.steps[6];
        assert!(render_reason(&async_step.reason, &catalog).contains("futures and the runtime"));
        assert_eq!(plan.total_minutes, 660);
        assert_eq!(plan.eta, date(2026, 12, 21));

        // The same goal with nothing carried over is the longer rules-only path.
        let empty = profile(&[], 60, 5);
        let strict = crate::domain::gap::gap(&empty, goal, &catalog).expect("gap");
        let cold = super::plan(&strict, &empty, &catalog, block, monday).expect("plan");
        assert_eq!(cold.total_minutes, 810);
        assert!(cold.total_minutes > plan.total_minutes);
    }

    #[test]
    fn a_weekend_is_not_a_study_day_when_the_week_is_five_days() {
        let (_, plan) = planned(
            r#"[{"id":1,"name":"A","parent_id":null}]"#,
            r#"[{"id":1,"minutes":30,"requires":[],"transfers_from":[]}]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":1,"level":"working"}]}]"#,
            "g",
            &profile(&[], 60, 5),
            20,
            date(2026, 12, 5),
        );
        // Saturday 5 December 2026. The one study session lands on Monday.
        assert_eq!(plan.anchor.weekday(), Weekday::Sat);
        assert_eq!(plan.eta, date(2026, 12, 7));
    }

    #[test]
    fn zero_availability_is_rejected() {
        let err = planned_err(Availability {
            minutes_per_day: 0,
            days_per_week: 5,
            target_date: None,
        });
        assert_eq!(err, PlanError::NoDailyMinutes);
        let err = planned_err(Availability {
            minutes_per_day: 30,
            days_per_week: 0,
            target_date: Some(date(2026, 12, 20)),
        });
        assert_eq!(err, PlanError::BadDaysPerWeek);
    }

    fn planned_err(availability: Availability) -> PlanError {
        let catalog = Catalog::from_strs(
            r#"[{"id":1,"name":"A","parent_id":null}]"#,
            r#"[{"id":1,"minutes":30,"requires":[],"transfers_from":[]}]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":1,"level":"working"}]}]"#,
        )
        .expect("catalog");
        let learner = Profile {
            skills: Vec::new(),
            availability,
            goal_id: GoalId::new("g"),
        };
        let goal = catalog.goal("g").expect("goal");
        let gap = skills_to_plan(&learner, goal, &catalog).expect("gap");
        let block = NonZeroU16::new(20).expect("block");
        plan(&gap, &learner, &catalog, block, date(2026, 12, 7)).expect_err("availability")
    }
}
