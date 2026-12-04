use crate::domain::{GapAnalysis, LearningPath, Profile};
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone)]
pub struct Storage {
    data_dir: PathBuf,
    profiles: Arc<RwLock<HashMap<String, Profile>>>,
    gaps: Arc<RwLock<HashMap<String, GapAnalysis>>>,
    paths: Arc<RwLock<HashMap<String, LearningPath>>>,
}

impl Storage {
    pub fn new<P: AsRef<Path>>(data_dir: P) -> Result<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        fs::create_dir_all(&data_dir)?;

        let storage = Self {
            data_dir,
            profiles: Arc::new(RwLock::new(HashMap::new())),
            gaps: Arc::new(RwLock::new(HashMap::new())),
            paths: Arc::new(RwLock::new(HashMap::new())),
        };

        storage.load_all()?;
        Ok(storage)
    }

    fn load_all(&self) -> Result<()> {
        self.load_profiles()?;
        self.load_gaps()?;
        self.load_paths()?;
        Ok(())
    }

    fn profiles_file(&self) -> PathBuf {
        self.data_dir.join("profiles.json")
    }

    fn gaps_file(&self) -> PathBuf {
        self.data_dir.join("gaps.json")
    }

    fn paths_file(&self) -> PathBuf {
        self.data_dir.join("paths.json")
    }

    fn load_profiles(&self) -> Result<()> {
        let path = self.profiles_file();
        if path.exists() {
            let content = fs::read_to_string(path)?;
            let profiles: HashMap<String, Profile> = serde_json::from_str(&content)?;
            *self.profiles.write().map_err(|e| {
                Error::StorageError(format!("Failed to acquire write lock: {}", e))
            })? = profiles;
        }
        Ok(())
    }

    fn load_gaps(&self) -> Result<()> {
        let path = self.gaps_file();
        if path.exists() {
            let content = fs::read_to_string(path)?;
            let gaps: HashMap<String, GapAnalysis> = serde_json::from_str(&content)?;
            *self.gaps.write().map_err(|e| {
                Error::StorageError(format!("Failed to acquire write lock: {}", e))
            })? = gaps;
        }
        Ok(())
    }

    fn load_paths(&self) -> Result<()> {
        let path = self.paths_file();
        if path.exists() {
            let content = fs::read_to_string(path)?;
            let paths: HashMap<String, LearningPath> = serde_json::from_str(&content)?;
            *self.paths.write().map_err(|e| {
                Error::StorageError(format!("Failed to acquire write lock: {}", e))
            })? = paths;
        }
        Ok(())
    }

    fn save_profiles(&self) -> Result<()> {
        let profiles = self
            .profiles
            .read()
            .map_err(|e| Error::StorageError(format!("Failed to acquire read lock: {}", e)))?;
        let content = serde_json::to_string_pretty(&*profiles)?;
        fs::write(self.profiles_file(), content)?;
        Ok(())
    }

    fn save_gaps(&self) -> Result<()> {
        let gaps = self
            .gaps
            .read()
            .map_err(|e| Error::StorageError(format!("Failed to acquire read lock: {}", e)))?;
        let content = serde_json::to_string_pretty(&*gaps)?;
        fs::write(self.gaps_file(), content)?;
        Ok(())
    }

    fn save_paths(&self) -> Result<()> {
        let paths = self
            .paths
            .read()
            .map_err(|e| Error::StorageError(format!("Failed to acquire read lock: {}", e)))?;
        let content = serde_json::to_string_pretty(&*paths)?;
        fs::write(self.paths_file(), content)?;
        Ok(())
    }

    pub fn create_profile(&self, profile: Profile) -> Result<Profile> {
        let id = profile.id.clone();
        self.profiles
            .write()
            .map_err(|e| Error::StorageError(format!("Failed to acquire write lock: {}", e)))?
            .insert(id, profile.clone());
        self.save_profiles()?;
        Ok(profile)
    }

    pub fn get_profile(&self, id: &str) -> Result<Profile> {
        self.profiles
            .read()
            .map_err(|e| Error::StorageError(format!("Failed to acquire read lock: {}", e)))?
            .get(id)
            .cloned()
            .ok_or_else(|| Error::ProfileNotFound(id.to_string()))
    }

    pub fn update_profile(&self, id: &str, profile: Profile) -> Result<Profile> {
        let mut profiles = self
            .profiles
            .write()
            .map_err(|e| Error::StorageError(format!("Failed to acquire write lock: {}", e)))?;

        if !profiles.contains_key(id) {
            return Err(Error::ProfileNotFound(id.to_string()));
        }

        profiles.insert(id.to_string(), profile.clone());
        drop(profiles);
        self.save_profiles()?;
        Ok(profile)
    }

    pub fn save_gap_analysis(&self, gap: GapAnalysis) -> Result<GapAnalysis> {
        let profile_id = gap.profile_id.clone();
        self.gaps
            .write()
            .map_err(|e| Error::StorageError(format!("Failed to acquire write lock: {}", e)))?
            .insert(profile_id, gap.clone());
        self.save_gaps()?;
        Ok(gap)
    }

    pub fn get_gap_analysis(&self, profile_id: &str) -> Result<GapAnalysis> {
        self.gaps
            .read()
            .map_err(|e| Error::StorageError(format!("Failed to acquire read lock: {}", e)))?
            .get(profile_id)
            .cloned()
            .ok_or_else(|| {
                Error::StorageError(format!("No gap analysis for profile {}", profile_id))
            })
    }

    pub fn save_learning_path(&self, path: LearningPath) -> Result<LearningPath> {
        let profile_id = path.profile_id.clone();
        self.paths
            .write()
            .map_err(|e| Error::StorageError(format!("Failed to acquire write lock: {}", e)))?
            .insert(profile_id, path.clone());
        self.save_paths()?;
        Ok(path)
    }

    pub fn get_learning_path(&self, profile_id: &str) -> Result<LearningPath> {
        self.paths
            .read()
            .map_err(|e| Error::StorageError(format!("Failed to acquire read lock: {}", e)))?
            .get(profile_id)
            .cloned()
            .ok_or_else(|| {
                Error::StorageError(format!("No learning path for profile {}", profile_id))
            })
    }
}
