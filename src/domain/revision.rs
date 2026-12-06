//! Plan revisions. Re-planning returns a new revision and leaves the old one alone.

use super::catalog::Catalog;
use super::diff::{diff, PlanDiff};
use super::error::PlanError;
use super::gap::{force_skills, skills_to_plan};
use super::plan::{finalize, is_study_day, next_study_day_after, plan, Plan};
use super::types::{Goal, GoalId, Profile, RevisionId, RevisionSource, SkillId};
use chrono::{DateTime, Local, NaiveDate, TimeDelta, TimeZone, Utc};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;

/// A clock the planner can be given. Tests use [`FixedClock`].
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;

    /// The learner's local calendar date. This is not the UTC date of [`Self::now`].
    fn today(&self) -> NaiveDate;
}

/// The machine clock. Planning never reads the clock except through this trait.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }

    fn today(&self) -> NaiveDate {
        let local = Local::now();
        let utc = local.with_timezone(&Utc);
        let offset = TimeDelta::try_seconds(i64::from(local.offset().local_minus_utc()))
            .unwrap_or(TimeDelta::zero());
        local_date(utc, offset)
    }
}

/// The calendar date of `utc` after adding `offset`.
///
/// `offset` is how far the local zone is from UTC. West of UTC is negative.
/// An overflow keeps the UTC date.
pub fn local_date(utc: DateTime<Utc>, offset: TimeDelta) -> NaiveDate {
    match utc.checked_add_signed(offset) {
        Some(local) => local.date_naive(),
        None => utc.date_naive(),
    }
}

/// A clock fixed at one instant, for tests and for a replayed demo.
///
/// `today` is the local calendar date. It is stored on its own so a UTC
/// instant just after midnight does not move the plan onto the next day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedClock {
    now: DateTime<Utc>,
    today: NaiveDate,
}

impl FixedClock {
    /// Midnight UTC on `date`, with that date as the local day.
    pub fn on(date: NaiveDate) -> Self {
        let now = match date.and_hms_opt(0, 0, 0) {
            Some(time) => Utc.from_utc_datetime(&time),
            None => DateTime::UNIX_EPOCH,
        };
        Self { now, today: date }
    }

    /// `utc` read at `offset_east` from UTC. UTC-3 is a delta of minus three hours.
    pub fn at_offset(utc: DateTime<Utc>, offset_east: TimeDelta) -> Self {
        Self {
            now: utc,
            today: local_date(utc, offset_east),
        }
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.now
    }

    fn today(&self) -> NaiveDate {
        self.today
    }
}

/// One stored plan. Revisions are never edited in place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRevision {
    pub id: RevisionId,
    pub parent: Option<RevisionId>,
    pub source: RevisionSource,
    pub goal_id: GoalId,
    pub created_at: DateTime<Utc>,
    pub plan: Plan,
}

/// Append-only history. Recording a revision does not change the earlier ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionLog {
    revisions: Vec<PlanRevision>,
}

impl RevisionLog {
    /// One valid revision. A parent on that revision is rejected.
    pub fn start(revision: PlanRevision) -> Result<Self, PlanError> {
        Self::from_revisions(vec![revision])
    }

    /// Checks that ids are unique and that each revision's parent is the
    /// previous revision. The first revision has no parent.
    pub fn from_revisions(revisions: Vec<PlanRevision>) -> Result<Self, PlanError> {
        validate_chain(&revisions)?;
        Ok(Self { revisions })
    }

    /// Appends a revision with the next id. The goal id is copied from the tip.
    pub fn append(
        &mut self,
        source: RevisionSource,
        plan: Plan,
        clock: &dyn Clock,
    ) -> Result<RevisionId, PlanError> {
        let Some(latest) = self.revisions.last() else {
            return Err(PlanError::EmptyRevisionLog);
        };
        let Some(next) = latest.id.0.checked_add(1) else {
            return Err(PlanError::DuplicateRevision(latest.id));
        };
        let id = RevisionId(next);
        if self.revisions.iter().any(|existing| existing.id == id) {
            return Err(PlanError::DuplicateRevision(id));
        }
        self.revisions.push(PlanRevision {
            id,
            parent: Some(latest.id),
            source,
            goal_id: latest.goal_id.clone(),
            created_at: clock.now(),
            plan,
        });
        Ok(id)
    }

    pub fn revisions(&self) -> &[PlanRevision] {
        &self.revisions
    }

    pub fn latest(&self) -> Option<&PlanRevision> {
        self.revisions.last()
    }

    /// Appends `revision` when the log plus that revision would still load.
    pub fn record(&mut self, revision: PlanRevision) -> Result<(), PlanError> {
        let mut proposed = self.revisions.clone();
        proposed.push(revision);
        validate_chain(&proposed)?;
        self.revisions = proposed;
        Ok(())
    }
}

/// The same rules `from_revisions` uses on the way back in.
fn validate_chain(revisions: &[PlanRevision]) -> Result<(), PlanError> {
    if revisions.is_empty() {
        return Err(PlanError::EmptyRevisionLog);
    }
    let mut seen = BTreeSet::new();
    for (index, revision) in revisions.iter().enumerate() {
        if !seen.insert(revision.id) {
            return Err(PlanError::DuplicateRevision(revision.id));
        }
        if index == 0 {
            if revision.parent.is_some() {
                return Err(PlanError::BrokenRevisionChain(revision.id));
            }
            continue;
        }
        let previous = &revisions[index - 1];
        if revision.parent != Some(previous.id) || revision.id <= previous.id {
            return Err(PlanError::BrokenRevisionChain(revision.id));
        }
    }
    Ok(())
}

impl Serialize for RevisionLog {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.revisions.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for RevisionLog {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let revisions = Vec::<PlanRevision>::deserialize(deserializer)?;
        Self::from_revisions(revisions).map_err(D::Error::custom)
    }
}

/// The first revision: a rules plan for `goal`, scheduled from `clock.today()`.
pub fn initial_revision(
    profile: &Profile,
    goal: &Goal,
    catalog: &Catalog,
    block_minutes: NonZeroU16,
    clock: &dyn Clock,
) -> Result<PlanRevision, PlanError> {
    let gap = skills_to_plan(profile, goal, catalog)?;
    let plan = plan(&gap, profile, catalog, block_minutes, clock.today())?;
    Ok(PlanRevision {
        id: RevisionId(1),
        parent: None,
        source: RevisionSource::Initial,
        goal_id: goal.id.clone(),
        created_at: clock.now(),
        plan,
    })
}

/// Marks block `part` done. `part` is 1-based and must be the next unfinished block.
///
/// A repeated click is rejected: the part has to be `done_blocks + 1`.
pub fn complete_block(
    current: &PlanRevision,
    skill_id: SkillId,
    part: u16,
    profile: &Profile,
    clock: &dyn Clock,
) -> Result<PlanRevision, PlanError> {
    let mut steps = current.plan.steps.clone();
    let Some(step) = steps.iter_mut().find(|step| step.skill_id == skill_id) else {
        return Err(PlanError::StepNotInPlan(skill_id));
    };
    if step.is_done() {
        return Err(PlanError::AlreadyDone(skill_id));
    }
    if part != step.done_blocks.saturating_add(1) {
        return Err(PlanError::StaleBlock {
            skill: skill_id,
            part,
        });
    }
    if !step.blocks.iter().any(|block| block.part == part) {
        return Err(PlanError::StaleBlock {
            skill: skill_id,
            part,
        });
    }
    step.done_blocks = part;
    let anchor = schedule_from(current.plan.anchor, clock);
    let plan = finalize(steps, anchor, &profile.availability)?;
    Ok(child(
        current,
        RevisionSource::UserEdit,
        current.goal_id.clone(),
        plan,
        clock,
    ))
}

/// Marks one step done. The step stays in the plan, and the ETA uses what is left.
pub fn complete_step(
    current: &PlanRevision,
    skill_id: SkillId,
    profile: &Profile,
    clock: &dyn Clock,
) -> Result<PlanRevision, PlanError> {
    let mut steps = current.plan.steps.clone();
    let Some(step) = steps.iter_mut().find(|step| step.skill_id == skill_id) else {
        return Err(PlanError::StepNotInPlan(skill_id));
    };
    if step.is_done() {
        return Err(PlanError::AlreadyDone(skill_id));
    }
    step.done_blocks = u16::try_from(step.blocks.len()).unwrap_or(u16::MAX);
    let anchor = schedule_from(current.plan.anchor, clock);
    let plan = finalize(steps, anchor, &profile.availability)?;
    Ok(child(
        current,
        RevisionSource::UserEdit,
        current.goal_id.clone(),
        plan,
        clock,
    ))
}

/// The first day the schedule may still use: the later of the stored anchor and today.
pub(crate) fn schedule_from(anchor: NaiveDate, clock: &dyn Clock) -> NaiveDate {
    let today = clock.today();
    if anchor > today {
        anchor
    } else {
        today
    }
}

/// Whether "Can't today" may still push this plan.
///
/// The anchor must still be today or earlier, and `today` must be a study
/// day. A weekend push would record an empty revision. The page asks this
/// instead of deciding in the template.
pub fn missed_day_available(plan: &Plan, today: NaiveDate, days_per_week: u8) -> bool {
    plan.anchor <= today && is_study_day(today, days_per_week)
}

/// "Can't today": the same steps, scheduled from the next study day.
///
/// This is the only missed-day behaviour in this step. Offering to move a
/// target date, add a block, or downgrade lessons is later work.
pub fn replan_missed_day(
    current: &PlanRevision,
    profile: &Profile,
    clock: &dyn Clock,
) -> Result<PlanRevision, PlanError> {
    if !is_study_day(clock.today(), profile.availability.days_per_week) {
        return Err(PlanError::NotAStudyDay);
    }
    if current.plan.anchor > clock.today() {
        return Err(PlanError::PlanStartsAfterToday);
    }
    let base = schedule_from(current.plan.anchor, clock);
    let anchor = next_study_day_after(base, profile.availability.days_per_week)?;
    let plan = finalize(current.plan.steps.clone(), anchor, &profile.availability)?;
    Ok(child(
        current,
        RevisionSource::Replan,
        current.goal_id.clone(),
        plan,
        clock,
    ))
}

/// Rebuilds the path for a new goal. A step with any finished blocks keeps
/// those blocks and that progress, including a skill the new goal no longer
/// asks for. A finished step keeps the action it had when it was completed.
pub fn replan_goal(
    current: &PlanRevision,
    profile: &Profile,
    goal: &Goal,
    catalog: &Catalog,
    block_minutes: NonZeroU16,
    clock: &dyn Clock,
) -> Result<PlanRevision, PlanError> {
    // Any block already studied stays, including a step the new goal dropped.
    let progressed: BTreeMap<SkillId, _> = current
        .plan
        .steps
        .iter()
        .filter(|step| step.done_blocks > 0)
        .map(|step| (step.skill_id, step.clone()))
        .collect();
    let progressed_ids: BTreeSet<SkillId> = progressed.keys().copied().collect();
    let fresh = skills_to_plan(profile, goal, catalog)?;
    let fresh_ids: BTreeSet<SkillId> = fresh.skills.iter().map(|item| item.skill_id).collect();
    let desired = force_skills(fresh, &progressed_ids, profile, goal, catalog);
    let anchor = schedule_from(current.plan.anchor, clock);
    let mut planned = plan(&desired, profile, catalog, block_minutes, anchor)?;
    for step in &mut planned.steps {
        if let Some(previous) = progressed.get(&step.skill_id) {
            let kept = !fresh_ids.contains(&step.skill_id);
            *step = previous.clone();
            step.kept_from_previous_goal = kept;
        }
    }
    let plan = finalize(planned.steps, anchor, &profile.availability)?;
    Ok(child(
        current,
        RevisionSource::Replan,
        goal.id.clone(),
        plan,
        clock,
    ))
}

/// The diff a re-plan shows. Convenience for callers that hold revisions.
pub fn revision_diff(before: &PlanRevision, after: &PlanRevision) -> PlanDiff {
    diff(&before.plan, &after.plan)
}

pub(crate) fn child(
    current: &PlanRevision,
    source: RevisionSource,
    goal_id: GoalId,
    plan: Plan,
    clock: &dyn Clock,
) -> PlanRevision {
    PlanRevision {
        id: RevisionId(current.id.0.saturating_add(1)),
        parent: Some(current.id),
        source,
        goal_id,
        created_at: clock.now(),
        plan,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::Catalog;
    use crate::domain::diff::{PlanDiff, StepChange};
    use crate::domain::plan::study_days_missed;
    use crate::domain::types::{Action, Availability};
    use chrono::{Datelike, Local, TimeDelta, TimeZone, Utc, Weekday};
    use std::sync::Arc;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("date")
    }

    fn catalog() -> Catalog {
        Catalog::from_strs(
            r#"[
                {"id":1,"name":"Ownership","parent_id":null},
                {"id":2,"name":"Borrowing","parent_id":1},
                {"id":3,"name":"Async","parent_id":1},
                {"id":4,"name":"Cargo","parent_id":null}
            ]"#,
            r#"[
                {"id":1,"minutes":40,"requires":[],"transfers_from":[]},
                {"id":2,"minutes":40,"requires":[{"id":1,"kind":"hard"}],"transfers_from":[]},
                {"id":3,"minutes":40,"requires":[{"id":2,"kind":"hard"}],"transfers_from":[]},
                {"id":4,"minutes":40,"requires":[],"transfers_from":[]}
            ]"#,
            r#"[
                {"id":"web","name":"Web","required":[{"skill_id":3,"level":"working"}]},
                {"id":"tool","name":"Tool","required":[{"skill_id":4,"level":"working"}]}
            ]"#,
        )
        .expect("catalog")
    }

    fn web_plan(clock: &dyn Clock, days: u8) -> (Catalog, Profile, PlanRevision) {
        let catalog = catalog();
        let profile = Profile {
            skills: Vec::new(),
            availability: Availability {
                minutes_per_day: 40,
                days_per_week: days,
                target_date: None,
            },
            goal_id: GoalId::new("web"),
        };
        let goal = catalog.goal("web").expect("web").clone();
        let block = NonZeroU16::new(20).expect("block");
        let revision = initial_revision(&profile, &goal, &catalog, block, clock).expect("plan");
        (catalog, profile, revision)
    }

    #[test]
    fn a_revision_records_its_goal() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = web_plan(&clock, 7);
        assert_eq!(revision.goal_id.as_str(), "web");
        assert_eq!(profile.goal_id.as_str(), "web");

        let missed = replan_missed_day(&revision, &profile, &clock).expect("missed");
        assert_eq!(missed.goal_id.as_str(), "web");

        let tool = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let changed =
            replan_goal(&revision, &profile, &tool, &catalog, block, &clock).expect("goal");
        assert_eq!(changed.goal_id.as_str(), "tool");
    }

    #[test]
    fn a_target_date_does_not_change_a_missed_day() {
        let friday = FixedClock::on(date(2026, 12, 11));
        let catalog = catalog();
        let profile = Profile {
            skills: Vec::new(),
            availability: Availability {
                minutes_per_day: 60,
                days_per_week: 5,
                target_date: None,
            },
            goal_id: GoalId::new("tool"),
        };
        let goal = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let revision = initial_revision(&profile, &goal, &catalog, block, &friday).expect("plan");
        let without = replan_missed_day(&revision, &profile, &friday).expect("push");

        let mut dated = profile.clone();
        dated.availability.target_date = Some(date(2026, 12, 18));
        let with_date = replan_missed_day(&revision, &dated, &friday).expect("push");
        assert_eq!(with_date.plan.anchor, without.plan.anchor);
        assert_eq!(with_date.plan.eta, without.plan.eta);
        assert_eq!(with_date.plan.steps, without.plan.steps);
        assert_eq!(dated.availability.target_date, Some(date(2026, 12, 18)));
    }

    #[test]
    fn a_profile_skill_keeps_years_and_origin() {
        use crate::domain::types::{Level, Origin, ProfileSkill};
        let skill = ProfileSkill {
            skill_id: SkillId(26),
            level: Level::Working,
            years: Some(4),
            origin: Origin::User,
        };
        let profile = Profile {
            skills: vec![skill.clone()],
            availability: Availability {
                minutes_per_day: 30,
                days_per_week: 3,
                target_date: Some(date(2026, 12, 31)),
            },
            goal_id: GoalId::new("rust-backend"),
        };
        let json = serde_json::to_string(&profile).expect("serialize");
        let back: Profile = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, profile);
        assert_eq!(back.skills[0].years, Some(4));
        assert_eq!(back.skills[0].origin, Origin::User);
        assert_eq!(back.goal_id.as_str(), "rust-backend");
    }

    #[test]
    fn cant_today_is_hidden_once_the_plan_starts_after_today() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, profile, revision) = web_plan(&clock, 7);
        assert!(missed_day_available(
            &revision.plan,
            clock.today(),
            profile.availability.days_per_week
        ));
        let later = date(2026, 12, 9);
        assert!(missed_day_available(
            &revision.plan,
            later,
            profile.availability.days_per_week
        ));
        let once = replan_missed_day(&revision, &profile, &clock).expect("first push");
        assert!(!missed_day_available(
            &once.plan,
            clock.today(),
            profile.availability.days_per_week
        ));
        assert!(once.plan.anchor > clock.today());
    }

    #[test]
    fn cant_today_is_not_offered_on_a_weekend() {
        let saturday = FixedClock::on(date(2026, 12, 5));
        assert_eq!(saturday.today().weekday(), Weekday::Sat);
        let (_, profile, revision) = web_plan(&saturday, 5);
        assert_eq!(revision.plan.anchor, saturday.today());
        assert!(!missed_day_available(
            &revision.plan,
            saturday.today(),
            profile.availability.days_per_week
        ));
        let err = replan_missed_day(&revision, &profile, &saturday).expect_err("weekend");
        assert_eq!(err, PlanError::NotAStudyDay);
        assert_eq!(revision.plan.anchor, saturday.today());
    }

    #[test]
    fn a_dropped_step_with_progress_is_marked_kept() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = web_plan(&clock, 7);
        assert!(revision
            .plan
            .steps
            .iter()
            .all(|step| !step.kept_from_previous_goal));
        let done = complete_block(&revision, SkillId(1), 1, &profile, &clock).expect("block");
        let tool = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let changed = replan_goal(&done, &profile, &tool, &catalog, block, &clock).expect("goal");
        let kept = changed
            .plan
            .steps
            .iter()
            .find(|step| step.skill_id == SkillId(1))
            .expect("kept ownership");
        assert!(kept.kept_from_previous_goal);
        assert!(changed
            .plan
            .steps
            .iter()
            .filter(|step| step.skill_id != SkillId(1))
            .all(|step| !step.kept_from_previous_goal));

        let json = serde_json::to_value(&changed.plan.steps[0]).expect("json");
        let mut without = json;
        without
            .as_object_mut()
            .expect("object")
            .remove("kept_from_previous_goal");
        let restored: crate::domain::plan::Step = serde_json::from_value(without).expect("default");
        assert!(!restored.kept_from_previous_goal);
    }

    #[test]
    fn cant_today_twice_on_the_same_day_pushes_once() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, profile, revision) = web_plan(&clock, 7);
        assert_eq!(revision.plan.anchor, clock.today());
        let once = replan_missed_day(&revision, &profile, &clock).expect("first push");
        assert_eq!(once.plan.anchor, date(2026, 12, 8));
        let err = replan_missed_day(&once, &profile, &clock).expect_err("second push");
        assert_eq!(err, PlanError::PlanStartsAfterToday);
        assert_eq!(once.plan.anchor, date(2026, 12, 8));
        assert_eq!(once.plan.eta, date(2026, 12, 10));
    }

    #[test]
    fn missed_day_pushes_the_eta() {
        let friday = FixedClock::on(date(2026, 12, 11));
        assert_eq!(friday.today().weekday(), Weekday::Fri);
        let catalog = catalog();
        let profile = Profile {
            skills: Vec::new(),
            availability: Availability {
                minutes_per_day: 60,
                days_per_week: 5,
                target_date: None,
            },
            goal_id: GoalId::new("tool"),
        };
        let goal = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let revision = initial_revision(&profile, &goal, &catalog, block, &friday).expect("plan");
        assert_eq!(revision.plan.eta, date(2026, 12, 11));

        let pushed = replan_missed_day(&revision, &profile, &friday).expect("replan");
        assert_eq!(pushed.plan.steps, revision.plan.steps);
        assert_eq!(pushed.plan.eta, date(2026, 12, 14));
        assert_eq!(pushed.plan.eta.weekday(), Weekday::Mon);
        let delta = revision_diff(&revision, &pushed);
        assert!(delta.changes.is_empty());
        assert_eq!(delta.eta_delta_days, 3);
        assert_eq!(delta.total_minutes_delta, 0);
    }

    #[test]
    fn completing_a_step_later_does_not_leave_the_eta_in_the_past() {
        let start = FixedClock::on(date(2026, 12, 7));
        let (_, profile, revision) = web_plan(&start, 7);
        assert_eq!(revision.plan.anchor, date(2026, 12, 7));
        let later = FixedClock::on(date(2026, 12, 28));
        let done = complete_step(&revision, SkillId(1), &profile, &later).expect("done");
        assert!(done.plan.eta >= date(2026, 12, 28));
    }

    #[test]
    fn a_goal_change_keeps_a_missed_day_anchor() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = web_plan(&clock, 7);
        let missed = replan_missed_day(&revision, &profile, &clock).expect("missed");
        assert_eq!(missed.plan.anchor, date(2026, 12, 8));
        let tool = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let changed = replan_goal(&missed, &profile, &tool, &catalog, block, &clock).expect("goal");
        assert_eq!(changed.plan.anchor, date(2026, 12, 8));
    }

    #[test]
    fn replan_never_loses_or_uncompletes_done_steps() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = web_plan(&clock, 7);
        assert_eq!(
            revision
                .plan
                .steps
                .iter()
                .map(|step| step.skill_id.0)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        let done = complete_step(&revision, SkillId(1), &profile, &clock).expect("done");
        let ownership = done
            .plan
            .steps
            .iter()
            .find(|step| step.skill_id == SkillId(1))
            .expect("ownership");
        assert!(ownership.is_done());
        assert_eq!(ownership.action, Action::Learn);

        let missed = replan_missed_day(&done, &profile, &clock).expect("missed");
        let after_miss = missed
            .plan
            .steps
            .iter()
            .find(|step| step.skill_id == SkillId(1))
            .expect("ownership");
        assert!(after_miss.is_done());
        assert_eq!(after_miss.action, Action::Learn);
        assert_eq!(after_miss.minutes, ownership.minutes);
        assert!(missed.plan.eta > done.plan.eta);

        let tool = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let changed = replan_goal(&done, &profile, &tool, &catalog, block, &clock).expect("goal");
        let kept: Vec<_> = changed
            .plan
            .steps
            .iter()
            .filter(|step| step.skill_id == SkillId(1))
            .collect();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].is_done());
        assert_eq!(kept[0].action, Action::Learn);
        assert!(changed
            .plan
            .steps
            .iter()
            .any(|step| step.skill_id == SkillId(4)));
        assert!(!changed
            .plan
            .steps
            .iter()
            .any(|step| step.skill_id == SkillId(2) || step.skill_id == SkillId(3)));
        // The profile still has no Rust skill, so a fresh plan would teach
        // ownership again. The completed step is not reopened.
        assert!(changed
            .plan
            .steps
            .iter()
            .all(|step| step.skill_id != SkillId(1) || step.is_done()));
    }

    #[test]
    fn every_replan_creates_a_revision_and_a_diff() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = web_plan(&clock, 7);
        let missed = replan_missed_day(&revision, &profile, &clock).expect("missed");
        assert_eq!(missed.source, RevisionSource::Replan);
        assert_eq!(missed.parent, Some(revision.id));
        assert_ne!(missed.id, revision.id);
        assert!(revision_diff(&revision, &missed).eta_delta_days > 0);

        let done = complete_step(&revision, SkillId(1), &profile, &clock).expect("done");
        assert_eq!(done.source, RevisionSource::UserEdit);
        let tool = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let changed = replan_goal(&done, &profile, &tool, &catalog, block, &clock).expect("goal");
        assert_eq!(changed.source, RevisionSource::Replan);
        assert_eq!(changed.parent, Some(done.id));
        let delta = revision_diff(&done, &changed);
        assert!(delta.changes.iter().any(|change| matches!(
            change,
            StepChange::Added { skill_id, .. } if *skill_id == SkillId(4)
        )));
        assert!(delta.changes.iter().any(|change| matches!(
            change,
            StepChange::Removed { skill_id, .. } if *skill_id == SkillId(3)
        )));
        assert_ne!(delta.total_minutes_delta, 0);
    }

    #[test]
    fn goal_change_does_not_move_done_steps() {
        let catalog = Catalog::from_strs(
            r#"[
                {"id":1,"name":"One","parent_id":null},
                {"id":2,"name":"Two","parent_id":null},
                {"id":3,"name":"Three","parent_id":null}
            ]"#,
            r#"[
                {"id":1,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":2,"minutes":30,"requires":[],"transfers_from":[]},
                {"id":3,"minutes":30,"requires":[],"transfers_from":[]}
            ]"#,
            r#"[
                {"id":"first","name":"First","required":[
                    {"skill_id":1,"level":"working"},
                    {"skill_id":2,"level":"working"},
                    {"skill_id":3,"level":"working"}
                ]},
                {"id":"later","name":"Later","required":[
                    {"skill_id":2,"level":"working"},
                    {"skill_id":3,"level":"working"}
                ]}
            ]"#,
        )
        .expect("catalog");
        let profile = Profile {
            skills: Vec::new(),
            availability: Availability {
                minutes_per_day: 60,
                days_per_week: 5,
                target_date: None,
            },
            goal_id: GoalId::new("first"),
        };
        let clock = FixedClock::on(date(2026, 12, 7));
        let first = catalog.goal("first").expect("first").clone();
        let block = NonZeroU16::new(20).expect("block");
        let revision = initial_revision(&profile, &first, &catalog, block, &clock).expect("plan");
        assert_eq!(
            revision
                .plan
                .steps
                .iter()
                .map(|step| step.skill_id.0)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        let done = complete_step(&revision, SkillId(1), &profile, &clock).expect("done");
        let later = catalog.goal("later").expect("later").clone();
        let changed =
            replan_goal(&done, &profile, &later, &catalog, block, &clock).expect("replan");
        assert_eq!(
            changed
                .plan
                .steps
                .iter()
                .map(|step| step.skill_id.0)
                .collect::<Vec<_>>(),
            vec![2, 3, 1]
        );
        assert!(changed
            .plan
            .steps
            .iter()
            .any(|step| step.skill_id == SkillId(1) && step.is_done()));
        let delta = revision_diff(&done, &changed);
        assert!(
            delta.changes.iter().all(|change| !matches!(
                change,
                StepChange::Moved { skill_id, .. } if *skill_id == SkillId(1)
            )),
            "a done step was reported as moved: {:?}",
            delta.changes
        );
    }

    #[test]
    fn goal_change_replans_and_keeps_done_steps() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = web_plan(&clock, 7);
        let done = complete_step(&revision, SkillId(1), &profile, &clock).expect("done");
        let tool = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let changed = replan_goal(&done, &profile, &tool, &catalog, block, &clock).expect("goal");
        assert_eq!(changed.plan.steps.len(), 2);
        assert!(changed
            .plan
            .steps
            .iter()
            .any(|step| step.skill_id == SkillId(1) && step.is_done()));
        assert!(changed
            .plan
            .steps
            .iter()
            .any(|step| step.skill_id == SkillId(4) && !step.is_done()));
    }

    #[test]
    fn nothing_changes_without_a_user_action() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = web_plan(&clock, 7);
        let snapshot = revision.clone();
        let goal = catalog.goal("web").expect("web");
        let _ = crate::domain::gap::gap(&profile, goal, &catalog);
        let _ = crate::domain::plan::plan_goal(
            &profile,
            goal,
            &catalog,
            NonZeroU16::new(20).expect("block"),
            clock.today(),
        );
        let _ = study_days_missed(date(2026, 12, 7), date(2026, 12, 9), 5);
        assert_eq!(revision, snapshot);

        let next = replan_missed_day(&revision, &profile, &clock).expect("replan");
        assert_eq!(revision, snapshot);
        assert!(next.plan.eta > snapshot.plan.eta);

        let mut log = RevisionLog::start(snapshot.clone()).expect("log");
        log.record(next).expect("append");
        assert_eq!(log.revisions()[0], snapshot);
        assert_eq!(log.revisions().len(), 2);
        let skipped = replan_missed_day(&snapshot, &profile, &clock).expect("sibling");
        let err = log.record(skipped.clone()).expect_err("not the tip");
        let mut chain = log.revisions().to_vec();
        chain.push(skipped);
        assert_eq!(err, RevisionLog::from_revisions(chain).expect_err("reload"));
        assert_eq!(log.revisions()[0], snapshot);
        assert_eq!(log.revisions().len(), 2);
    }

    #[test]
    fn missed_study_days_are_counted_from_the_clock() {
        assert_eq!(
            study_days_missed(date(2026, 12, 7), date(2026, 12, 9), 5).expect("count"),
            1
        );
        // Friday to Monday crosses the weekend, which is not a study day.
        assert_eq!(
            study_days_missed(date(2026, 12, 11), date(2026, 12, 14), 5).expect("count"),
            0
        );
    }

    #[test]
    fn the_clock_is_send_and_sync() {
        fn shared<T: Send + Sync + ?Sized>() {}
        shared::<dyn Clock>();
    }

    #[test]
    fn replan_functions_accept_a_shared_clock() {
        let clock: Arc<dyn Clock> = Arc::new(FixedClock::on(date(2026, 12, 7)));
        let (catalog, profile, revision) = web_plan(clock.as_ref(), 7);
        let missed = replan_missed_day(&revision, &profile, clock.as_ref()).expect("missed day");
        let done = complete_step(&revision, SkillId(1), &profile, clock.as_ref()).expect("done");
        let tool = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let changed =
            replan_goal(&done, &profile, &tool, &catalog, block, clock.as_ref()).expect("goal");
        assert_eq!(missed.source, RevisionSource::Replan);
        assert!(changed
            .plan
            .steps
            .iter()
            .any(|step| step.skill_id == SkillId(1) && step.is_done()));
    }

    #[test]
    fn the_system_clock_uses_the_local_date() {
        let now = SystemClock.now();
        assert!(now >= DateTime::UNIX_EPOCH);
        assert_eq!(SystemClock.today(), Local::now().date_naive());
    }

    #[test]
    fn local_date_applies_the_zone_offset() {
        // 21:00 on Dec 7 in UTC-3 is 00:00 UTC on Dec 8.
        let utc = Utc
            .with_ymd_and_hms(2026, 12, 8, 0, 0, 0)
            .single()
            .expect("utc instant");
        let offset = TimeDelta::try_hours(-3).expect("offset");
        assert_eq!(local_date(utc, offset), date(2026, 12, 7));
        assert_eq!(
            FixedClock::at_offset(utc, offset).today(),
            date(2026, 12, 7)
        );
    }

    #[test]
    fn a_late_evening_west_of_utc_keeps_the_local_date() {
        // 21:00 on Dec 7 in UTC-3 is 00:00 UTC on Dec 8.
        let utc = Utc
            .with_ymd_and_hms(2026, 12, 8, 0, 0, 0)
            .single()
            .expect("utc instant");
        assert_eq!(utc.date_naive(), date(2026, 12, 8));
        let offset = TimeDelta::try_hours(-3).expect("offset");
        let clock = FixedClock::at_offset(utc, offset);
        assert_eq!(clock.today(), date(2026, 12, 7));

        let (_, _, revision) = web_plan(&clock, 7);
        assert_eq!(revision.plan.anchor, date(2026, 12, 7));
        // Days strictly between Dec 5 and the local date. UTC would count two.
        let missed = study_days_missed(date(2026, 12, 5), clock.today(), 7).expect("count");
        assert_eq!(missed, 1);
    }

    #[test]
    fn a_revision_round_trips_through_json() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = web_plan(&clock, 5);
        let json = serde_json::to_string(&revision).expect("serialize revision");
        let back: PlanRevision = serde_json::from_str(&json).expect("deserialize revision");
        assert_eq!(back, revision);

        let profile_json = serde_json::to_string(&profile).expect("serialize profile");
        let profile_back: Profile =
            serde_json::from_str(&profile_json).expect("deserialize profile");
        assert_eq!(profile_back, profile);

        let done = complete_step(&revision, SkillId(1), &profile, &clock).expect("done");
        let tool = catalog.goal("tool").expect("tool").clone();
        let block = NonZeroU16::new(20).expect("block");
        let changed = replan_goal(&done, &profile, &tool, &catalog, block, &clock).expect("goal");
        let delta = revision_diff(&done, &changed);
        assert!(
            !delta.changes.is_empty(),
            "the round-trip has to cover a real change"
        );
        let diff_json = serde_json::to_string(&delta).expect("serialize diff");
        let diff_back: PlanDiff = serde_json::from_str(&diff_json).expect("deserialize diff");
        assert_eq!(diff_back, delta);
    }

    fn long_lesson(clock: &dyn Clock) -> (Catalog, Profile, PlanRevision) {
        let catalog = Catalog::from_strs(
            r#"[{"id":1,"name":"Long","parent_id":null},{"id":2,"name":"Other","parent_id":null}]"#,
            r#"[
                {"id":1,"minutes":50,"requires":[],"transfers_from":[]},
                {"id":2,"minutes":40,"requires":[],"transfers_from":[]}
            ]"#,
            r#"[
                {"id":"long","name":"Long","required":[{"skill_id":1,"level":"working"}]},
                {"id":"other","name":"Other","required":[{"skill_id":2,"level":"working"}]}
            ]"#,
        )
        .expect("catalog");
        let profile = Profile {
            skills: Vec::new(),
            availability: Availability {
                minutes_per_day: 60,
                days_per_week: 5,
                target_date: None,
            },
            goal_id: GoalId::new("long"),
        };
        let goal = catalog.goal("long").expect("long").clone();
        let block = NonZeroU16::new(20).expect("block");
        let revision = initial_revision(&profile, &goal, &catalog, block, clock).expect("plan");
        (catalog, profile, revision)
    }

    #[test]
    fn complete_block_reduces_remaining_minutes() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, profile, revision) = long_lesson(&clock);
        assert_eq!(revision.plan.remaining_minutes, 50);
        assert_eq!(
            revision.plan.steps[0]
                .blocks
                .iter()
                .map(|block| block.minutes)
                .collect::<Vec<_>>(),
            vec![20, 20, 10]
        );

        let once = complete_block(&revision, SkillId(1), 1, &profile, &clock).expect("part 1");
        assert_eq!(once.plan.steps[0].done_blocks, 1);
        assert!(!once.plan.steps[0].is_done());
        assert_eq!(once.plan.remaining_minutes, 30);
        assert_eq!(once.plan.total_minutes, 50);

        let twice = complete_block(&once, SkillId(1), 2, &profile, &clock).expect("part 2");
        assert_eq!(twice.plan.remaining_minutes, 10);
        let finished = complete_block(&twice, SkillId(1), 3, &profile, &clock).expect("part 3");
        assert!(finished.plan.steps[0].is_done());
        assert_eq!(finished.plan.remaining_minutes, 0);
    }

    #[test]
    fn completing_a_stale_block_fails() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, profile, revision) = long_lesson(&clock);
        let err = complete_block(&revision, SkillId(1), 2, &profile, &clock).expect_err("ahead");
        assert_eq!(
            err,
            PlanError::StaleBlock {
                skill: SkillId(1),
                part: 2,
            }
        );
        assert_eq!(revision.plan.remaining_minutes, 50);

        let once = complete_block(&revision, SkillId(1), 1, &profile, &clock).expect("part 1");
        let err = complete_block(&once, SkillId(1), 1, &profile, &clock).expect_err("repeat");
        assert_eq!(
            err,
            PlanError::StaleBlock {
                skill: SkillId(1),
                part: 1,
            }
        );
        assert_eq!(once.plan.steps[0].done_blocks, 1);
        assert_eq!(once.plan.remaining_minutes, 30);
    }

    #[test]
    fn a_replan_keeps_completed_blocks() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (catalog, profile, revision) = long_lesson(&clock);
        let once = complete_block(&revision, SkillId(1), 1, &profile, &clock).expect("part 1");
        let kept_blocks = once.plan.steps[0].blocks.clone();
        assert_eq!(once.plan.steps[0].done_blocks, 1);

        let missed = replan_missed_day(&once, &profile, &clock).expect("missed");
        assert_eq!(missed.plan.steps[0].blocks, kept_blocks);
        assert_eq!(missed.plan.steps[0].done_blocks, 1);

        // A smaller block length would resplit the lesson. Finished blocks stay.
        let goal = catalog.goal("other").expect("other").clone();
        let changed = replan_goal(
            &once,
            &profile,
            &goal,
            &catalog,
            NonZeroU16::new(10).expect("block"),
            &clock,
        )
        .expect("goal");
        let kept = changed
            .plan
            .steps
            .iter()
            .find(|step| step.skill_id == SkillId(1))
            .expect("progressed skill stays");
        assert_eq!(kept.blocks, kept_blocks);
        assert_eq!(kept.done_blocks, 1);
        assert_eq!(kept.minutes, 50);
    }

    #[test]
    fn from_revisions_rejects_an_empty_list() {
        assert_eq!(
            RevisionLog::from_revisions(Vec::new()).expect_err("empty"),
            PlanError::EmptyRevisionLog
        );
        assert!(serde_json::from_str::<RevisionLog>("[]").is_err());
    }

    #[test]
    fn record_on_an_empty_log_rejects_a_parent() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, _, revision) = web_plan(&clock, 7);
        let mut log = RevisionLog {
            revisions: Vec::new(),
        };
        let mut parented = revision;
        parented.parent = Some(RevisionId(1));
        let err = log.record(parented.clone()).expect_err("parent");
        assert_eq!(err, PlanError::BrokenRevisionChain(parented.id));
        assert!(log.revisions().is_empty());
    }

    #[test]
    fn record_and_reload_agree_on_a_low_id() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, _, revision) = web_plan(&clock, 7);
        let mut log = RevisionLog::from_revisions(vec![revision.clone()]).expect("log");
        let mut low = revision.clone();
        low.id = RevisionId(0);
        low.parent = Some(revision.id);
        let recorded = log.record(low.clone());
        let mut chain = log.revisions().to_vec();
        chain.push(low);
        let reloaded = RevisionLog::from_revisions(chain);
        assert_eq!(recorded.expect_err("low id"), reloaded.expect_err("reload"));
        assert_eq!(log.revisions().len(), 1);
    }

    #[test]
    fn from_revisions_rejects_a_bad_parent() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, profile, revision) = web_plan(&clock, 7);
        let mut child = replan_missed_day(&revision, &profile, &clock).expect("child");
        child.parent = Some(RevisionId(99));
        let err =
            RevisionLog::from_revisions(vec![revision.clone(), child.clone()]).expect_err("parent");
        assert_eq!(err, PlanError::BrokenRevisionChain(child.id));

        let json = serde_json::to_string(&vec![revision, child]).expect("serialize");
        let parsed = serde_json::from_str::<RevisionLog>(&json);
        assert!(parsed.is_err(), "a bad parent must not deserialize");
    }

    #[test]
    fn append_hands_out_the_next_id() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, _, revision) = web_plan(&clock, 7);
        let mut log = RevisionLog::from_revisions(vec![revision.clone()]).expect("log");
        let plan = revision.plan.clone();
        let second = log
            .append(RevisionSource::Replan, plan.clone(), &clock)
            .expect("second");
        let third = log
            .append(RevisionSource::UserEdit, plan, &clock)
            .expect("third");
        assert_eq!(second, RevisionId(revision.id.0 + 1));
        assert_eq!(third, RevisionId(revision.id.0 + 2));
        assert_eq!(log.revisions()[1].parent, Some(revision.id));
        assert_eq!(log.revisions()[2].parent, Some(second));
        assert_eq!(log.revisions()[1].source, RevisionSource::Replan);
        assert_eq!(log.revisions()[2].id, third);

        let json = serde_json::to_string(&log).expect("serialize log");
        let back: RevisionLog = serde_json::from_str(&json).expect("deserialize log");
        assert_eq!(back, log);
    }

    #[test]
    fn completing_an_unknown_step_fails() {
        let clock = FixedClock::on(date(2026, 12, 7));
        let (_, profile, revision) = web_plan(&clock, 7);
        let err = complete_step(&revision, SkillId(4), &profile, &clock).expect_err("missing");
        assert_eq!(err, PlanError::StepNotInPlan(SkillId(4)));
        let done = complete_step(&revision, SkillId(1), &profile, &clock).expect("done");
        let err = complete_step(&done, SkillId(1), &profile, &clock).expect_err("twice");
        assert_eq!(err, PlanError::AlreadyDone(SkillId(1)));
    }
}
