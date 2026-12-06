//! Profile and revision log as one JSON file.
//!
//! Edits run one at a time behind an async mutex. Each one writes the file to
//! a temp name in the store directory on the blocking pool and renames it
//! before the in-memory copy changes. The blocking task owns the mutex guard
//! and does both the write and the swap, so an edit dropped mid-write still
//! leaves the file and memory the same. The `std::sync` lock only guards the
//! swap of a shared `Arc`, so it is never held during file I/O or across an
//! `.await`.

use super::error::AppError;
use crate::domain::{
    initial_revision, Catalog, Clock, Level, Origin, PlanRevision, Profile, ProfileSkill,
    RevisionLog,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tokio::sync::Mutex;

const FILE_NAME: &str = "state.json";
const TEMP_NAME: &str = "state.json.tmp";

fn stored_version() -> u32 {
    1
}

/// On-disk profile and revision log, as it is read.
///
/// `version` is 1. A later field needs `#[serde(default)]` so a file written
/// here still loads. Unknown fields are ignored for the same reason.
#[derive(Debug, Deserialize)]
struct StoredState {
    #[expect(
        dead_code,
        reason = "parsed so a malformed version still fails the load; nothing reads it yet"
    )]
    #[serde(default = "stored_version")]
    version: u32,
    #[serde(default)]
    profile: Option<Profile>,
    #[serde(default)]
    revisions: Vec<PlanRevision>,
}

/// The same layout, borrowed from memory, so a save does not copy the state.
#[derive(Serialize)]
struct StoredStateRef<'a> {
    version: u32,
    profile: Option<&'a Profile>,
    revisions: &'a [PlanRevision],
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

    /// The revision log, in order. Empty before the first plan.
    pub(super) fn revisions(&self) -> &[PlanRevision] {
        self.log
            .as_ref()
            .map(RevisionLog::revisions)
            .unwrap_or_default()
    }

    pub(super) fn latest(&self) -> Option<&PlanRevision> {
        self.log.as_ref()?.latest()
    }
}

/// An owned copy of the saved state, for a test or a caller outside the web
/// module. Pages borrow [`Store::current`] instead. The revision list is the
/// log, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub profile: Option<Profile>,
    pub revisions: Vec<PlanRevision>,
}

impl Snapshot {
    pub fn latest(&self) -> Option<&PlanRevision> {
        self.revisions.last()
    }
}

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
    /// The saved state. Readers clone the `Arc`; a save swaps in a new one.
    current: Arc<RwLock<Arc<Memory>>>,
    /// Held for a whole edit, file write and swap included, so edits run in
    /// order. A save moves the guard into its blocking task.
    writer: Arc<Mutex<()>>,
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
            current: Arc::new(RwLock::new(Arc::new(memory))),
            writer: Arc::new(Mutex::new(())),
        })
    }

    /// Copies the saved state. The copy is made after the lock is released.
    pub fn snapshot(&self) -> Result<Snapshot, AppError> {
        let memory = self.current()?;
        Ok(Snapshot {
            profile: memory.profile.clone(),
            revisions: memory.revisions().to_vec(),
        })
    }

    /// The saved state, shared rather than copied. The read lock is held only
    /// to clone the `Arc`.
    pub(super) fn current(&self) -> Result<Arc<Memory>, AppError> {
        self.current
            .read()
            .map(|guard| Arc::clone(&guard))
            .map_err(|_| poisoned())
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

    /// Runs `f` on a copy of the saved state and saves the copy when it
    /// changed. `f` gets a copy because it may fail after changing part of
    /// it; a failed edit or a failed write leaves the saved state as it was.
    /// Edits queue on the writer, so each one starts from the last save.
    /// The write and the swap run together on the blocking pool, holding the
    /// writer, so dropping the edit mid-write cannot split them.
    pub(super) async fn edit<T>(
        &self,
        f: impl FnOnce(&mut Memory) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let writing = Arc::clone(&self.writer).lock_owned().await;
        let current = self.current()?;
        let mut next = Memory::clone(&current);
        let value = f(&mut next)?;
        if !goals_match(&next) {
            return Err(AppError::Store);
        }
        if next != *current {
            let bytes = encode(&next)?;
            let store = self.clone();
            tokio::task::spawn_blocking(move || {
                let _writing = writing;
                write_atomic(&store.dir, &bytes)?;
                store.install(next)
            })
            .await
            .map_err(join_failure)??;
        }
        Ok(value)
    }

    /// Startup only: the demo seed runs before the router serves requests.
    /// It refuses rather than wait when an edit holds the writer, because it
    /// runs on a runtime thread.
    fn replace(&self, memory: Memory) -> Result<(), AppError> {
        if !goals_match(&memory) {
            return Err(AppError::Store);
        }
        let _writing = self.writer.try_lock().map_err(|_| busy())?;
        write_atomic(&self.dir, &encode(&memory)?)?;
        self.install(memory)
    }

    /// Swaps in the saved state. Only the `Arc` changes under the lock.
    fn install(&self, memory: Memory) -> Result<(), AppError> {
        *self.current.write().map_err(|_| poisoned())? = Arc::new(memory);
        Ok(())
    }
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

fn encode(memory: &Memory) -> Result<Vec<u8>, AppError> {
    let stored = StoredStateRef {
        version: stored_version(),
        profile: memory.profile.as_ref(),
        revisions: memory.revisions(),
    };
    let mut bytes = serde_json::to_vec_pretty(&stored).map_err(json_failure)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Blocking: call it from startup or from `spawn_blocking`.
fn write_atomic(dir: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let temp = dir.join(TEMP_NAME);
    let dest = dir.join(FILE_NAME);
    fs::write(&temp, bytes).map_err(io_failure)?;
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

fn join_failure(err: tokio::task::JoinError) -> AppError {
    tracing::error!(
        panicked = err.is_panic(),
        "stored state write did not finish"
    );
    AppError::Store
}

fn busy() -> AppError {
    tracing::error!(kind = "busy", "stored state is being written");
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

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_edits_all_land_and_match_the_file() {
        let dir = fresh();
        let store = Store::open(&dir).expect("open");
        let catalog = Catalog::from_embedded().expect("catalog");
        let clock = FixedClock::on(NaiveDate::from_ymd_opt(2026, 12, 7).expect("date"));
        store
            .seed_demo(&catalog, NonZeroU16::new(20).expect("block"), &clock)
            .expect("seed");

        let edits: Vec<_> = (0..16)
            .map(|_| {
                let store = store.clone();
                tokio::spawn(async move {
                    store
                        .edit(|memory| {
                            let profile = memory.profile.as_mut().ok_or(AppError::Store)?;
                            profile.availability.minutes_per_day += 1;
                            Ok(())
                        })
                        .await
                })
            })
            .collect();
        for edit in edits {
            edit.await.expect("join").expect("edit");
        }

        let saved = Store::open(&dir).expect("reload").snapshot().expect("snap");
        let minutes = saved
            .profile
            .as_ref()
            .map(|profile| profile.availability.minutes_per_day);
        assert_eq!(minutes, Some(60 + 16));
        assert_eq!(store.snapshot().expect("snap"), saved);
    }

    #[test]
    fn a_dropped_edit_leaves_memory_and_the_file_the_same() {
        use std::future::Future;
        use std::sync::mpsc;
        use std::task::Poll;

        // One blocking thread runs its tasks in order. Holding it keeps the
        // edit's write queued until the edit has been dropped.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .build()
            .expect("runtime");
        let dir = fresh();
        let store = Store::open(&dir).expect("open");
        let catalog = Catalog::from_embedded().expect("catalog");
        let clock = FixedClock::on(NaiveDate::from_ymd_opt(2026, 12, 7).expect("date"));
        store
            .seed_demo(&catalog, NonZeroU16::new(20).expect("block"), &clock)
            .expect("seed");

        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let blocker = runtime.spawn_blocking(move || {
            started_tx.send(()).expect("started");
            release_rx.recv().expect("release");
        });
        started_rx.recv().expect("blocker running");

        runtime.block_on(async {
            let mut edit = Box::pin(store.edit(|memory| {
                let profile = memory.profile.as_mut().ok_or(AppError::Store)?;
                profile.availability.minutes_per_day += 1;
                Ok(())
            }));
            let first = std::future::poll_fn(|cx| Poll::Ready(edit.as_mut().poll(cx))).await;
            assert!(first.is_pending(), "the write should wait for the thread");
        });

        release_tx.send(()).expect("release");
        runtime.block_on(async {
            blocker.await.expect("blocker");
            tokio::task::spawn_blocking(|| ())
                .await
                .expect("queued write finished");
        });

        let saved = Store::open(&dir).expect("reload").snapshot().expect("snap");
        let minutes = saved
            .profile
            .as_ref()
            .map(|profile| profile.availability.minutes_per_day);
        assert_eq!(minutes, Some(61));
        assert_eq!(store.snapshot().expect("snap"), saved);
        assert!(store.writer.try_lock().is_ok(), "the writer is free again");
    }
}
