//! Profile and revision log as one JSON file.
//!
//! The file is written to a temp name in the store directory and renamed
//! before the in-memory copy changes. The lock is `std::sync` and is not held
//! across an `.await`.

use super::error::AppError;
use crate::domain::{
    initial_revision, Catalog, Clock, Level, Origin, Profile, ProfileSkill, RevisionLog,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

const FILE_NAME: &str = "state.json";
const TEMP_NAME: &str = "state.json.tmp";

fn stored_version() -> u32 {
    1
}

/// On-disk profile and revision log.
///
/// `version` is 1. A later field needs `#[serde(default)]` so a file written
/// here still loads. Unknown fields are ignored for the same reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct StoredState {
    #[serde(default = "stored_version")]
    version: u32,
    #[serde(default)]
    profile: Option<Profile>,
    #[serde(default)]
    revisions: Vec<crate::domain::PlanRevision>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Memory {
    pub(super) profile: Option<Profile>,
    pub(super) log: Option<RevisionLog>,
}

impl Memory {
    fn empty() -> Self {
        Self {
            profile: None,
            log: None,
        }
    }
}

/// What a page or a test reads. The revision list is the log, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub profile: Option<Profile>,
    pub revisions: Vec<crate::domain::PlanRevision>,
}

impl Snapshot {
    pub fn latest(&self) -> Option<&crate::domain::PlanRevision> {
        self.revisions.last()
    }
}

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
    inner: Arc<RwLock<Memory>>,
}

impl Store {
    /// Loads `state.json` from `dir`, creating the directory when it is missing.
    /// An empty directory is an empty profile and no plan.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, AppError> {
        let dir = dir.into();
        fs::create_dir_all(&dir).map_err(io_failure)?;
        let memory = load(&dir)?;
        Ok(Self {
            dir,
            inner: Arc::new(RwLock::new(memory)),
        })
    }

    pub fn snapshot(&self) -> Result<Snapshot, AppError> {
        let guard = self.inner.read().map_err(|_| poisoned())?;
        Ok(Snapshot {
            profile: guard.profile.clone(),
            revisions: revisions_of(&guard),
        })
    }

    /// Replaces whatever is saved with the demo profile and its first plan.
    pub fn seed_demo(
        &self,
        catalog: &Catalog,
        block_minutes: NonZeroU16,
        clock: &dyn Clock,
    ) -> Result<(), AppError> {
        let profile = demo_profile(catalog)?;
        let goal = catalog
            .goal(profile.goal_id.as_str())
            .ok_or(AppError::UnknownGoal)?
            .clone();
        let revision = initial_revision(&profile, &goal, catalog, block_minutes, clock)?;
        let memory = Memory {
            profile: Some(profile),
            log: Some(RevisionLog::start(revision)?),
        };
        self.replace(memory)
    }

    pub(super) fn edit<T>(
        &self,
        f: impl FnOnce(&mut Memory) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let mut guard = self.inner.write().map_err(|_| poisoned())?;
        let mut next = guard.clone();
        let value = f(&mut next)?;
        if !goals_match(&next) {
            return Err(AppError::Store);
        }
        if next != *guard {
            write_atomic(&self.dir, &next)?;
            *guard = next;
        }
        Ok(value)
    }

    fn replace(&self, memory: Memory) -> Result<(), AppError> {
        if !goals_match(&memory) {
            return Err(AppError::Store);
        }
        let mut guard = self.inner.write().map_err(|_| poisoned())?;
        write_atomic(&self.dir, &memory)?;
        *guard = memory;
        Ok(())
    }
}

fn revisions_of(memory: &Memory) -> Vec<crate::domain::PlanRevision> {
    memory
        .log
        .as_ref()
        .map(|log| log.revisions().to_vec())
        .unwrap_or_default()
}

fn goals_match(memory: &Memory) -> bool {
    match (
        memory.profile.as_ref(),
        memory.log.as_ref().and_then(|log| log.latest()),
    ) {
        (Some(profile), Some(latest)) => profile.goal_id == latest.goal_id,
        _ => true,
    }
}

fn load(dir: &Path) -> Result<Memory, AppError> {
    let path = dir.join(FILE_NAME);
    if !path.exists() {
        return Ok(Memory::empty());
    }
    let bytes = fs::read(&path).map_err(io_failure)?;
    let stored: StoredState = serde_json::from_slice(&bytes).map_err(json_failure)?;
    let log = if stored.revisions.is_empty() {
        None
    } else {
        Some(RevisionLog::from_revisions(stored.revisions).map_err(revision_failure)?)
    };
    let memory = Memory {
        profile: stored.profile,
        log,
    };
    if !goals_match(&memory) {
        return Err(AppError::GoalMismatch);
    }
    Ok(memory)
}

fn write_atomic(dir: &Path, memory: &Memory) -> Result<(), AppError> {
    let stored = StoredState {
        version: stored_version(),
        profile: memory.profile.clone(),
        revisions: revisions_of(memory),
    };
    let mut bytes = serde_json::to_vec_pretty(&stored).map_err(json_failure)?;
    bytes.push(b'\n');
    let temp = dir.join(TEMP_NAME);
    let dest = dir.join(FILE_NAME);
    fs::write(&temp, &bytes).map_err(io_failure)?;
    fs::rename(&temp, &dest).map_err(io_failure)?;
    Ok(())
}

fn io_failure(err: std::io::Error) -> AppError {
    tracing::error!(kind = ?err.kind(), "stored state could not be accessed");
    AppError::Store
}

fn json_failure(err: serde_json::Error) -> AppError {
    tracing::error!(kind = ?err.classify(), "stored state could not be parsed");
    AppError::Store
}

fn revision_failure(err: crate::domain::PlanError) -> AppError {
    tracing::error!(kind = %err, "stored revisions could not be loaded");
    AppError::Store
}

fn poisoned() -> AppError {
    tracing::error!(kind = "poisoned", "stored state lock is poisoned");
    AppError::LockPoisoned
}

fn demo_profile(catalog: &Catalog) -> Result<Profile, AppError> {
    let mut skills = Vec::new();
    // Years are for the coach. The rules planner ignores them.
    for (id, years) in [(26, 8), (33, 6), (49, 5), (256, 8), (452, 4)] {
        skills.push(ProfileSkill {
            skill_id: catalog.skill_id(id).ok_or(AppError::UnknownSkill)?,
            level: Level::Working,
            years: Some(years),
            origin: Origin::User,
        });
    }
    Ok(Profile {
        skills,
        availability: crate::domain::Availability {
            minutes_per_day: 60,
            days_per_week: 5,
            target_date: None,
        },
        goal_id: catalog
            .goal("rust-backend")
            .map(|goal| goal.id.clone())
            .ok_or(AppError::UnknownGoal)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{FixedClock, GoalId, Level, Origin};
    use chrono::NaiveDate;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn fresh() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "skillpath-store-{}-{nanos}-{n}",
            std::process::id()
        ))
    }

    #[test]
    fn a_missing_file_is_an_empty_profile() {
        let store = Store::open(fresh()).expect("open");
        let snap = store.snapshot().expect("snapshot");
        assert!(snap.profile.is_none());
        assert!(snap.revisions.is_empty());
    }

    #[test]
    fn missing_version_and_unknown_fields_still_load() {
        let dir = fresh();
        fs::create_dir_all(&dir).expect("dir");
        fs::write(
            dir.join(FILE_NAME),
            r#"{"revisions":[],"later":{"agent":true}}"#,
        )
        .expect("write");
        let snap = Store::open(&dir).expect("open").snapshot().expect("snap");
        assert!(snap.profile.is_none());
        assert!(snap.revisions.is_empty());
    }

    #[test]
    fn a_broken_chain_is_rejected_without_a_path() {
        let dir = fresh();
        fs::create_dir_all(&dir).expect("dir");
        fs::write(
            dir.join(FILE_NAME),
            r#"{"version":1,"revisions":[{"id":1,"parent":1,"source":"initial","goal_id":"g","created_at":"2026-12-07T00:00:00Z","plan":{"steps":[],"total_minutes":0,"remaining_minutes":0,"anchor":"2026-12-07","eta":"2026-12-07"}}]}"#,
        )
        .expect("write");
        let Err(err) = Store::open(&dir) else {
            panic!("a broken revision chain should not load");
        };
        let message = err.client_message();
        assert_eq!(err.status(), axum::http::StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!message.contains('/'));
        assert!(!message.contains(FILE_NAME));
    }

    #[test]
    fn a_goal_mismatch_fails_startup_without_a_path() {
        let dir = fresh();
        let store = Store::open(&dir).expect("open");
        let catalog = Catalog::from_embedded().expect("catalog");
        let clock = FixedClock::on(NaiveDate::from_ymd_opt(2026, 12, 7).expect("date"));
        store
            .seed_demo(&catalog, NonZeroU16::new(20).expect("block"), &clock)
            .expect("seed");
        let path = dir.join(FILE_NAME);
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        value["profile"]["goal_id"] = serde_json::json!("rust-fundamentals");
        fs::write(&path, serde_json::to_vec_pretty(&value).expect("encode")).expect("write");

        let Err(err) = Store::open(&dir) else {
            panic!("a mismatched goal should not load");
        };
        let message = err.to_string();
        assert!(message.contains("does not match"));
        assert!(!message.contains('/'));
        assert!(!message.contains(FILE_NAME));
        assert_eq!(err.client_message(), "Something went wrong.");
    }

    #[test]
    fn demo_seed_replaces_saved_state_and_reloads() {
        let dir = fresh();
        let store = Store::open(&dir).expect("open");
        let catalog = Catalog::from_embedded().expect("catalog");
        let clock = FixedClock::on(NaiveDate::from_ymd_opt(2026, 12, 7).expect("date"));
        store
            .seed_demo(&catalog, NonZeroU16::new(20).expect("block"), &clock)
            .expect("seed");

        let snap = Store::open(&dir).expect("reload").snapshot().expect("snap");
        let profile = snap.profile.expect("profile");
        assert_eq!(profile.goal_id, GoalId::new("rust-backend"));
        assert_eq!(profile.availability.minutes_per_day, 60);
        assert_eq!(profile.availability.days_per_week, 5);
        assert_eq!(profile.availability.target_date, None);
        let skills: Vec<_> = profile
            .skills
            .iter()
            .map(|skill| (skill.skill_id.get(), skill.level, skill.origin, skill.years))
            .collect();
        assert_eq!(
            skills,
            vec![
                (26, Level::Working, Origin::User, Some(8)),
                (33, Level::Working, Origin::User, Some(6)),
                (49, Level::Working, Origin::User, Some(5)),
                (256, Level::Working, Origin::User, Some(8)),
                (452, Level::Working, Origin::User, Some(4)),
            ]
        );
        assert_eq!(snap.revisions.len(), 1);
        assert_eq!(snap.revisions[0].goal_id.as_str(), "rust-backend");
        assert_eq!(snap.revisions[0].plan.anchor, clock.today());
        assert_eq!(snap.revisions[0].plan.total_minutes, 660);

        let raw: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.join(FILE_NAME)).expect("read"))
                .expect("json");
        assert_eq!(raw["version"], 1);
    }
}
