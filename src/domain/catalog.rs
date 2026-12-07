//! Embedded skill catalog. Validation reports ids and rules, never a file path.

use super::error::CatalogError;
use super::types::{Goal, PrereqKind, SkillId, SkillMeta};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Lowest curated lesson length, in minutes.
pub const MIN_MINUTES: u16 = 10;
/// Highest curated lesson length, in minutes.
pub const MAX_MINUTES: u16 = 240;
/// Lesson length used when a skill has no curated metadata.
pub const DEFAULT_MINUTES: u16 = 60;

#[derive(Debug, Clone)]
struct SkillNode {
    name: String,
    parent_id: Option<SkillId>,
}

/// Skills, curated metadata, and goal presets. Every skill has metadata:
/// curated rows where they exist, and [`DEFAULT_MINUTES`] with no edges otherwise.
#[derive(Debug, Clone)]
pub struct Catalog {
    skills: BTreeMap<SkillId, SkillNode>,
    metas: BTreeMap<SkillId, SkillMeta>,
    goals: Vec<Goal>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillRecord {
    id: SkillId,
    name: String,
    parent_id: Option<SkillId>,
}

impl Catalog {
    /// Parses and validates the three JSON documents.
    pub fn from_strs(skills: &str, meta: &str, goals: &str) -> Result<Self, CatalogError> {
        let skills = parse_skills(skills)?;
        let explicit = parse_meta(meta)?;
        let goals = parse_goals(goals)?;
        let skills = index_skills(skills)?;
        let explicit = index_meta(explicit, &skills)?;
        check_hard_cycle(&explicit)?;
        check_goals(&goals, &skills)?;
        check_curated(&goals, &explicit)?;
        let metas = materialize(&skills, explicit);
        Ok(Self {
            skills,
            metas,
            goals,
        })
    }

    /// The documents compiled into the binary.
    pub fn from_embedded() -> Result<Self, CatalogError> {
        Self::from_strs(
            include_str!("../../skills.json"),
            include_str!("../../data/skill_meta.json"),
            include_str!("../../data/goals.json"),
        )
    }

    pub fn skill_count(&self) -> usize {
        self.skills.len()
    }

    /// Every skill, in id order. The manual profile picker lists these.
    pub fn skills(&self) -> Vec<(SkillId, &str)> {
        self.skills
            .iter()
            .map(|(id, skill)| (*id, skill.name.as_str()))
            .collect()
    }

    pub fn contains(&self, id: SkillId) -> bool {
        self.skills.contains_key(&id)
    }

    /// A skill id that exists in this catalog, or `None` when `id` is unknown.
    pub fn skill_id(&self, id: u32) -> Option<SkillId> {
        let id = SkillId(id);
        self.contains(id).then_some(id)
    }

    /// The skill with this exact name, ignoring ASCII case and outer spaces.
    /// `None` when no skill has the name, or more than one does.
    pub fn skill_named(&self, name: &str) -> Option<SkillId> {
        let name = name.trim();
        let mut found = self
            .skills
            .iter()
            .filter(|(_, skill)| skill.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| *id);
        match (found.next(), found.next()) {
            (Some(id), None) => Some(id),
            _ => None,
        }
    }

    pub fn skill_name(&self, id: SkillId) -> Option<&str> {
        self.skills.get(&id).map(|skill| skill.name.as_str())
    }

    pub fn parent(&self, id: SkillId) -> Option<SkillId> {
        self.skills.get(&id).and_then(|skill| skill.parent_id)
    }

    pub fn meta(&self, id: SkillId) -> Option<&SkillMeta> {
        self.metas.get(&id)
    }

    pub fn goals(&self) -> &[Goal] {
        &self.goals
    }

    pub fn goal(&self, id: &str) -> Option<&Goal> {
        self.goals.iter().find(|goal| goal.id.as_str() == id)
    }

    /// Hard prerequisites only. Soft prerequisites do not order a plan.
    pub fn hard_prereqs(&self, id: SkillId) -> Vec<SkillId> {
        let Some(meta) = self.metas.get(&id) else {
            return Vec::new();
        };
        meta.requires
            .iter()
            .filter(|prereq| prereq.kind == PrereqKind::Hard)
            .map(|prereq| prereq.id)
            .collect()
    }
}

fn parse_skills(raw: &str) -> Result<Vec<SkillRecord>, CatalogError> {
    serde_json::from_str(raw).map_err(CatalogError::SkillsJson)
}

fn parse_meta(raw: &str) -> Result<Vec<SkillMeta>, CatalogError> {
    serde_json::from_str(raw).map_err(CatalogError::MetaJson)
}

fn parse_goals(raw: &str) -> Result<Vec<Goal>, CatalogError> {
    serde_json::from_str(raw).map_err(CatalogError::GoalsJson)
}

fn index_skills(records: Vec<SkillRecord>) -> Result<BTreeMap<SkillId, SkillNode>, CatalogError> {
    let mut skills = BTreeMap::new();
    for record in records {
        if record.name.trim().is_empty() {
            return Err(CatalogError::EmptySkillName(record.id));
        }
        if record.parent_id == Some(record.id) {
            return Err(CatalogError::SelfParent(record.id));
        }
        if skills
            .insert(
                record.id,
                SkillNode {
                    name: record.name,
                    parent_id: record.parent_id,
                },
            )
            .is_some()
        {
            return Err(CatalogError::DuplicateSkill(record.id));
        }
    }
    for (id, skill) in &skills {
        if let Some(parent) = skill.parent_id {
            if !skills.contains_key(&parent) {
                return Err(CatalogError::MissingParent { skill: *id, parent });
            }
        }
    }
    check_parent_cycles(&skills)?;
    Ok(skills)
}

fn check_parent_cycles(skills: &BTreeMap<SkillId, SkillNode>) -> Result<(), CatalogError> {
    for start in skills.keys().copied() {
        let mut seen = BTreeSet::new();
        let mut current = start;
        loop {
            if !seen.insert(current) {
                // Name a skill that repeats, not the skill that first reached the loop.
                return Err(CatalogError::ParentCycle(current));
            }
            let Some(parent) = skills.get(&current).and_then(|skill| skill.parent_id) else {
                break;
            };
            current = parent;
        }
    }
    Ok(())
}

fn index_meta(
    records: Vec<SkillMeta>,
    skills: &BTreeMap<SkillId, SkillNode>,
) -> Result<BTreeMap<SkillId, SkillMeta>, CatalogError> {
    let mut metas = BTreeMap::new();
    for mut record in records {
        if !skills.contains_key(&record.id) {
            return Err(CatalogError::UnknownMetaSkill(record.id));
        }
        if !(MIN_MINUTES..=MAX_MINUTES).contains(&record.minutes) {
            return Err(CatalogError::MinutesOutOfRange {
                skill: record.id,
                minutes: record.minutes,
                min: MIN_MINUTES,
                max: MAX_MINUTES,
            });
        }
        check_prereqs(&record, skills)?;
        check_transfers(&mut record, skills)?;
        let id = record.id;
        if metas.insert(id, record).is_some() {
            return Err(CatalogError::DuplicateMeta(id));
        }
    }
    Ok(metas)
}

fn check_prereqs(
    record: &SkillMeta,
    skills: &BTreeMap<SkillId, SkillNode>,
) -> Result<(), CatalogError> {
    let mut seen = BTreeSet::new();
    for prereq in &record.requires {
        if !skills.contains_key(&prereq.id) {
            return Err(CatalogError::UnknownPrereq {
                skill: record.id,
                requires: prereq.id,
            });
        }
        if !seen.insert(prereq.id) {
            return Err(CatalogError::DuplicatePrereq {
                skill: record.id,
                requires: prereq.id,
            });
        }
    }
    Ok(())
}

fn check_transfers(
    record: &mut SkillMeta,
    skills: &BTreeMap<SkillId, SkillNode>,
) -> Result<(), CatalogError> {
    let mut seen = BTreeSet::new();
    for transfer in &mut record.transfers_from {
        if !skills.contains_key(&transfer.from) {
            return Err(CatalogError::UnknownTransfer {
                skill: record.id,
                from: transfer.from,
            });
        }
        if !seen.insert(transfer.from) {
            return Err(CatalogError::DuplicateTransfer {
                skill: record.id,
                from: transfer.from,
            });
        }
        let why = transfer.why.trim().to_owned();
        if why.is_empty() {
            return Err(CatalogError::EmptyTransferReason {
                skill: record.id,
                from: transfer.from,
            });
        }
        transfer.why = why;
    }
    Ok(())
}

fn check_goals(goals: &[Goal], skills: &BTreeMap<SkillId, SkillNode>) -> Result<(), CatalogError> {
    let mut seen = BTreeSet::new();
    for goal in goals {
        if goal.id.as_str().trim().is_empty() {
            return Err(CatalogError::EmptyGoalId);
        }
        if !seen.insert(goal.id.clone()) {
            return Err(CatalogError::DuplicateGoal(goal.id.clone()));
        }
        if goal.name.trim().is_empty() {
            return Err(CatalogError::EmptyGoalName(goal.id.clone()));
        }
        if goal.required.is_empty() {
            return Err(CatalogError::EmptyGoal(goal.id.clone()));
        }
        let mut required = BTreeSet::new();
        for skill in &goal.required {
            if !skills.contains_key(&skill.skill_id) {
                return Err(CatalogError::UnknownGoalSkill {
                    goal: goal.id.clone(),
                    skill: skill.skill_id,
                });
            }
            if !required.insert(skill.skill_id) {
                return Err(CatalogError::DuplicateGoalSkill {
                    goal: goal.id.clone(),
                    skill: skill.skill_id,
                });
            }
        }
    }
    Ok(())
}

fn check_hard_cycle(metas: &BTreeMap<SkillId, SkillMeta>) -> Result<(), CatalogError> {
    if let Some(skill) = find_hard_cycle(metas) {
        return Err(CatalogError::HardCycle(skill));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Color {
    White,
    Gray,
    Black,
}

fn find_hard_cycle(metas: &BTreeMap<SkillId, SkillMeta>) -> Option<SkillId> {
    let mut edges: BTreeMap<SkillId, Vec<SkillId>> = BTreeMap::new();
    for (id, meta) in metas {
        let hard: Vec<SkillId> = meta
            .requires
            .iter()
            .filter(|prereq| prereq.kind == PrereqKind::Hard)
            .map(|prereq| prereq.id)
            .collect();
        for prereq in &hard {
            edges.entry(*prereq).or_default();
        }
        edges.insert(*id, hard);
    }

    let mut color: BTreeMap<SkillId, Color> = edges.keys().map(|id| (*id, Color::White)).collect();
    let nodes: Vec<SkillId> = edges.keys().copied().collect();
    for id in nodes {
        if color.get(&id).copied() == Some(Color::White) {
            if let Some(found) = visit(id, &edges, &mut color) {
                return Some(found);
            }
        }
    }
    None
}

fn visit(
    id: SkillId,
    edges: &BTreeMap<SkillId, Vec<SkillId>>,
    color: &mut BTreeMap<SkillId, Color>,
) -> Option<SkillId> {
    color.insert(id, Color::Gray);
    let next_ids = edges.get(&id).cloned().unwrap_or_default();
    for next in next_ids {
        match color.get(&next).copied().unwrap_or(Color::White) {
            Color::Gray => return Some(id),
            Color::Black => {}
            Color::White => {
                if let Some(found) = visit(next, edges, color) {
                    return Some(found);
                }
            }
        }
    }
    color.insert(id, Color::Black);
    None
}

fn check_curated(
    goals: &[Goal],
    explicit: &BTreeMap<SkillId, SkillMeta>,
) -> Result<(), CatalogError> {
    let mut stack: Vec<SkillId> = goals
        .iter()
        .flat_map(|goal| goal.required.iter().map(|skill| skill.skill_id))
        .collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(meta) = explicit.get(&id) else {
            return Err(CatalogError::Uncurated(id));
        };
        for prereq in &meta.requires {
            if prereq.kind == PrereqKind::Hard {
                stack.push(prereq.id);
            }
        }
    }
    Ok(())
}

fn materialize(
    skills: &BTreeMap<SkillId, SkillNode>,
    mut explicit: BTreeMap<SkillId, SkillMeta>,
) -> BTreeMap<SkillId, SkillMeta> {
    for id in skills.keys() {
        explicit.entry(*id).or_insert_with(|| SkillMeta {
            id: *id,
            minutes: DEFAULT_MINUTES,
            requires: Vec::new(),
            transfers_from: Vec::new(),
        });
    }
    explicit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::types::{GoalId, PrereqKind, Strength};

    fn skill_json(entries: &[(u32, &str, Option<u32>)]) -> String {
        let body: Vec<String> = entries
            .iter()
            .map(|(id, name, parent)| {
                let parent = match parent {
                    Some(parent) => parent.to_string(),
                    None => "null".to_string(),
                };
                format!(r#"{{"id":{id},"name":"{name}","parent_id":{parent}}}"#)
            })
            .collect();
        format!("[{}]", body.join(","))
    }

    fn meta_json(id: u32, minutes: u16, requires: &str, transfers: &str) -> String {
        format!(
            r#"[{{"id":{id},"minutes":{minutes},"requires":[{requires}],"transfers_from":[{transfers}]}}]"#
        )
    }

    fn goal_json(id: &str, skills: &[u32]) -> String {
        let required: Vec<String> = skills
            .iter()
            .map(|skill| format!(r#"{{"skill_id":{skill},"level":"working"}}"#))
            .collect();
        format!(
            r#"[{{"id":"{id}","name":"Goal","required":[{}]}}]"#,
            required.join(",")
        )
    }

    fn assert_no_path(err: &CatalogError) {
        let message = err.to_string();
        assert!(!message.contains('/'), "{message}");
        assert!(!message.contains(".json"), "{message}");
        assert!(!message.is_empty(), "{message}");
    }

    #[test]
    fn embedded_catalog_validates() {
        let catalog = Catalog::from_embedded().expect("embedded catalog should validate");
        assert_eq!(catalog.skill_count(), 114);
        assert_eq!(catalog.skills().len(), catalog.skill_count());
        assert!(catalog
            .skills()
            .iter()
            .any(|(id, name)| id.get() == 26 && *name == "TypeScript"));
        assert_eq!(catalog.goals().len(), 4);
        assert_eq!(catalog.goals()[0].id, "rust-backend");
        assert_eq!(
            catalog.goals()[0].name,
            "TypeScript developer to Rust backend"
        );

        let javascript = catalog.meta(SkillId(7)).expect("javascript");
        assert_eq!(javascript.minutes, DEFAULT_MINUTES);
        assert!(javascript.requires.is_empty());
        assert!(javascript.transfers_from.is_empty());

        let mut full = 0;
        let mut partial = 0;
        for meta in catalog.metas.values() {
            assert!(
                (MIN_MINUTES..=MAX_MINUTES).contains(&meta.minutes),
                "skill {} minutes",
                meta.id
            );
            for transfer in &meta.transfers_from {
                assert!(!transfer.why.is_empty());
                match transfer.strength {
                    Strength::Full => full += 1,
                    Strength::Partial => partial += 1,
                }
            }
        }
        assert!(full >= 1, "a Full transfer is part of the curated data");
        assert!(
            partial >= 1,
            "a Partial transfer is part of the curated data"
        );

        let async_rust = catalog.meta(SkillId(2006)).expect("async");
        assert!(async_rust
            .transfers_from
            .iter()
            .any(|transfer| transfer.strength == Strength::Full));
        assert!(async_rust
            .requires
            .iter()
            .any(|prereq| prereq.kind == PrereqKind::Hard));
        assert!(async_rust
            .requires
            .iter()
            .any(|prereq| prereq.kind == PrereqKind::Soft));
    }

    #[test]
    fn the_rust_track_groups_language_async_and_web() {
        let catalog = Catalog::from_embedded().expect("catalog");
        assert_eq!(catalog.skill_name(SkillId(2011)), Some("Language core"));
        assert_eq!(catalog.skill_name(SkillId(2012)), Some("Async"));
        assert_eq!(catalog.skill_name(SkillId(2013)), Some("Web and tooling"));
        assert_eq!(catalog.parent(SkillId(2011)), Some(SkillId(2000)));
        assert_eq!(catalog.parent(SkillId(2012)), Some(SkillId(2000)));
        assert_eq!(catalog.parent(SkillId(2013)), Some(SkillId(2000)));
        for id in 2001..=2005 {
            assert_eq!(
                catalog.parent(SkillId(id)),
                Some(SkillId(2011)),
                "skill {id}"
            );
        }
        for id in [2006, 2007] {
            assert_eq!(catalog.parent(SkillId(id)), Some(SkillId(2012)));
        }
        for id in [2008, 2009, 2010] {
            assert_eq!(catalog.parent(SkillId(id)), Some(SkillId(2013)));
        }
        for id in 2000..=2013 {
            let hard = catalog.hard_prereqs(SkillId(id));
            assert!(
                !hard.iter().any(|prereq| (2011..=2013).contains(&prereq.0)),
                "skill {id} treats a grouping parent as a prerequisite"
            );
        }
    }

    #[test]
    fn minutes_outside_the_range_fail_without_a_path() {
        let err = Catalog::from_strs(
            &skill_json(&[(1, "A", None)]),
            &meta_json(1, 9, "", ""),
            &goal_json("g", &[1]),
        )
        .unwrap_err();
        assert_no_path(&err);
        assert!(
            matches!(
                err,
                CatalogError::MinutesOutOfRange {
                    skill: SkillId(1),
                    minutes: 9,
                    min: MIN_MINUTES,
                    max: MAX_MINUTES,
                }
            ),
            "{err:?}"
        );

        let high = Catalog::from_strs(
            &skill_json(&[(1, "A", None)]),
            &meta_json(1, 241, "", ""),
            &goal_json("g", &[1]),
        )
        .unwrap_err();
        assert_no_path(&high);
        assert!(
            matches!(high, CatalogError::MinutesOutOfRange { minutes: 241, .. }),
            "{high:?}"
        );
    }

    #[test]
    fn hard_cycle_fails_without_a_path_and_a_soft_cycle_does_not() {
        let skills = skill_json(&[(1, "A", None), (2, "B", Some(1))]);
        let hard = r#"[
            {"id":1,"minutes":30,"requires":[{"id":2,"kind":"hard"}],"transfers_from":[]},
            {"id":2,"minutes":30,"requires":[{"id":1,"kind":"hard"}],"transfers_from":[]}
        ]"#;
        let err = Catalog::from_strs(&skills, hard, &goal_json("g", &[1])).unwrap_err();
        assert_no_path(&err);
        assert!(matches!(err, CatalogError::HardCycle(_)), "{err:?}");

        let soft = r#"[
            {"id":1,"minutes":30,"requires":[{"id":2,"kind":"soft"}],"transfers_from":[]},
            {"id":2,"minutes":30,"requires":[{"id":1,"kind":"soft"}],"transfers_from":[]}
        ]"#;
        assert!(Catalog::from_strs(&skills, soft, &goal_json("g", &[1])).is_ok());
    }

    #[test]
    fn unknown_ids_and_missing_curation_fail_cleanly() {
        let skills = skill_json(&[(1, "A", None), (2, "B", None)]);
        let meta = meta_json(1, 30, "", "");

        let unknown_goal = Catalog::from_strs(&skills, &meta, &goal_json("g", &[9])).unwrap_err();
        assert_no_path(&unknown_goal);
        assert!(
            matches!(
                &unknown_goal,
                CatalogError::UnknownGoalSkill { goal, skill: SkillId(9) } if *goal == GoalId::new("g")
            ),
            "{unknown_goal:?}"
        );

        let unknown_meta =
            Catalog::from_strs(&skills, &meta_json(9, 30, "", ""), &goal_json("g", &[1]))
                .unwrap_err();
        assert_no_path(&unknown_meta);
        assert!(
            matches!(unknown_meta, CatalogError::UnknownMetaSkill(SkillId(9))),
            "{unknown_meta:?}"
        );

        let uncurated = Catalog::from_strs(&skills, &meta, &goal_json("g", &[2])).unwrap_err();
        assert_no_path(&uncurated);
        assert!(
            matches!(uncurated, CatalogError::Uncurated(SkillId(2))),
            "{uncurated:?}"
        );

        let missing_prereq =
            r#"[{"id":2,"minutes":30,"requires":[{"id":1,"kind":"hard"}],"transfers_from":[]}]"#;
        let err = Catalog::from_strs(&skills, missing_prereq, &goal_json("g", &[2])).unwrap_err();
        assert!(
            matches!(err, CatalogError::Uncurated(SkillId(1))),
            "{err:?}"
        );
    }

    #[test]
    fn uncurated_skills_receive_defaults() {
        let skills = skill_json(&[(1, "A", None), (2, "B", Some(1))]);
        let catalog = Catalog::from_strs(&skills, &meta_json(1, 45, "", ""), &goal_json("g", &[1]))
            .expect("skill 2 is not reachable");
        let defaults = catalog.meta(SkillId(2)).expect("default meta");
        assert_eq!(defaults.minutes, DEFAULT_MINUTES);
        assert!(defaults.requires.is_empty());
        assert!(defaults.transfers_from.is_empty());
        assert_eq!(catalog.parent(SkillId(2)), Some(SkillId(1)));
    }

    #[test]
    fn a_parent_cycle_is_rejected() {
        let skills = skill_json(&[(1, "A", Some(2)), (2, "B", Some(1))]);
        let err = Catalog::from_strs(&skills, "[]", "[]").unwrap_err();
        assert_no_path(&err);
        assert!(matches!(err, CatalogError::ParentCycle(_)), "{err:?}");
    }

    #[test]
    fn a_parent_cycle_names_a_skill_in_the_loop() {
        // 1 points at the loop 5 → 6 → 5. The error must name 5 or 6, not 1.
        let skills = skill_json(&[
            (1, "Outside", Some(5)),
            (5, "Loop", Some(6)),
            (6, "Back", Some(5)),
        ]);
        let err = Catalog::from_strs(&skills, "[]", "[]").unwrap_err();
        assert_no_path(&err);
        match err {
            CatalogError::ParentCycle(id) => {
                assert!(
                    id == SkillId(5) || id == SkillId(6),
                    "cycle named {id}, which is outside the loop"
                );
            }
            other => panic!("expected a parent cycle, got {other}"),
        }
    }

    #[test]
    fn broken_json_does_not_name_a_file() {
        let err = Catalog::from_strs("{", "[]", "[]").unwrap_err();
        assert_no_path(&err);
        assert!(matches!(err, CatalogError::SkillsJson(_)), "{err:?}");
        assert!(std::error::Error::source(&err).is_some());
    }

    #[test]
    fn skill_named_matches_one_exact_name() {
        let catalog = Catalog::from_strs(
            &skill_json(&[(1, "Go", None), (2, "Go kit", None), (3, "go", None)]),
            &meta_json(2, 30, "", ""),
            &goal_json("g", &[2]),
        )
        .expect("catalog");
        assert_eq!(catalog.skill_named(" go kit "), Some(SkillId(2)));
        assert_eq!(catalog.skill_named("Go"), None, "two skills share the name");
        assert_eq!(catalog.skill_named("Go k"), None);
        assert_eq!(catalog.skill_named(""), None);

        let embedded = Catalog::from_embedded().expect("embedded catalog");
        assert_eq!(embedded.skill_named("Rust"), embedded.skill_id(2000));
        assert_eq!(embedded.skill_named("typescript"), embedded.skill_id(26));
    }

    #[test]
    fn every_embedded_name_picks_its_own_skill() {
        // The picker posts names, so each must be unique and must not read as an id.
        let catalog = Catalog::from_embedded().expect("embedded catalog");
        for (id, name) in catalog.skills() {
            assert_eq!(catalog.skill_named(name), Some(id), "{name}");
            assert!(name.trim().parse::<u32>().is_err(), "{name} reads as an id");
        }
    }

    #[test]
    fn skill_id_rejects_an_unknown_number() {
        let catalog = Catalog::from_strs(
            &skill_json(&[(1, "A", None)]),
            &meta_json(1, 30, "", ""),
            &goal_json("g", &[1]),
        )
        .expect("catalog");
        assert_eq!(catalog.skill_id(1).map(SkillId::get), Some(1));
        assert_eq!(catalog.skill_id(9), None);
    }

    #[test]
    fn a_transfer_needs_a_known_source_and_a_reason() {
        let skills = skill_json(&[(1, "A", None), (2, "B", None)]);
        let empty_why = r#"[{"id":1,"minutes":30,"requires":[],"transfers_from":[{"from":2,"strength":"partial","why":"  "}]}]"#;
        let err = Catalog::from_strs(&skills, empty_why, &goal_json("g", &[1])).unwrap_err();
        assert!(
            matches!(
                err,
                CatalogError::EmptyTransferReason {
                    skill: SkillId(1),
                    from: SkillId(2),
                }
            ),
            "{err:?}"
        );

        let missing = r#"[{"id":1,"minutes":30,"requires":[],"transfers_from":[{"from":9,"strength":"full","why":"because"}]}]"#;
        let err = Catalog::from_strs(&skills, missing, &goal_json("g", &[1])).unwrap_err();
        assert!(
            matches!(
                err,
                CatalogError::UnknownTransfer {
                    skill: SkillId(1),
                    from: SkillId(9),
                }
            ),
            "{err:?}"
        );
    }

    #[test]
    fn bounds_of_ten_and_two_hundred_forty_minutes_are_accepted() {
        for minutes in [MIN_MINUTES, MAX_MINUTES] {
            let catalog = Catalog::from_strs(
                &skill_json(&[(1, "A", None)]),
                &meta_json(1, minutes, "", ""),
                &goal_json("g", &[1]),
            )
            .expect("boundary minutes");
            assert_eq!(catalog.meta(SkillId(1)).unwrap().minutes, minutes);
        }
    }

    #[test]
    fn original_hundred_entries_are_byte_for_byte_unchanged() {
        let starter = include_str!("../../tests/fixtures/starter_skills.json");
        let current = include_str!("../../skills.json");
        assert!(
            starter.ends_with("\n]\n"),
            "starter fixture should be the original file"
        );
        // Drop the closing newline, bracket, and newline. The last original
        // object's bytes, including its closing brace, stay as they were.
        let prefix = &starter[..starter.len() - 3];
        assert!(
            current.starts_with(prefix),
            "the original 100 skills changed"
        );
        assert!(
            current[prefix.len()..].starts_with(",\n"),
            "new skills must be appended after the original entries"
        );

        let starter_values: Vec<serde_json::Value> = serde_json::from_str(starter).unwrap();
        let current_values: Vec<serde_json::Value> = serde_json::from_str(current).unwrap();
        assert_eq!(starter_values.len(), 100);
        assert!(current_values.len() > starter_values.len());
        assert_eq!(&current_values[..100], &starter_values[..]);

        let starter_ids: std::collections::BTreeSet<u64> = starter_values
            .iter()
            .map(|skill| skill["id"].as_u64().unwrap())
            .collect();
        for skill in &current_values[100..] {
            let id = skill["id"].as_u64().unwrap();
            assert!(
                id >= 2000,
                "added skill {id} is outside the Rust-track range"
            );
            assert!(!starter_ids.contains(&id), "added skill {id} collides");
            let keys: Vec<_> = skill.as_object().unwrap().keys().cloned().collect();
            assert_eq!(keys, ["id", "name", "parent_id"]);
        }
    }

    #[derive(serde::Deserialize)]
    struct ListedSkill {
        id: u32,
        name: String,
        parent_id: Option<u32>,
    }

    #[test]
    fn added_skills_are_listed_in_the_readme() {
        let current: Vec<ListedSkill> =
            serde_json::from_str(include_str!("../../skills.json")).unwrap();
        let readme = include_str!("../../README.md");
        assert!(current.len() > 100);
        let names: std::collections::BTreeMap<u32, &str> = current
            .iter()
            .map(|skill| (skill.id, skill.name.as_str()))
            .collect();
        for skill in &current[100..] {
            let parent = match skill.parent_id {
                Some(id) => names[&id],
                None => "—",
            };
            let row = format!("| {} | {} | {} |", skill.id, skill.name, parent);
            assert!(
                readme.contains(&row),
                "README does not list added skill {row}"
            );
        }
    }
}
