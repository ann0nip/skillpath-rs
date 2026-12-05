use crate::error::{Result, ServiceError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// A skill from the skills.json graph
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Skill {
    pub id: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u32>,
}

/// Skill graph loaded from skills.json
#[derive(Debug, Clone)]
pub struct SkillGraph {
    skills: HashMap<u32, Skill>,
    children: HashMap<u32, Vec<u32>>,
}

impl SkillGraph {
    /// Load and validate skills from a JSON file
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let content = fs::read_to_string(path)
            .map_err(|e| ServiceError::InvalidSkillData(format!("Failed to read file: {}", e)))?;

        let skills: Vec<Skill> = serde_json::from_str(&content).map_err(|e| {
            ServiceError::InvalidSkillData(format!("Failed to parse skills.json: {}", e))
        })?;

        Self::from_skills(skills)
    }

    /// Build graph from a list of skills
    pub fn from_skills(skills: Vec<Skill>) -> Result<Self> {
        let mut skill_map = HashMap::new();
        let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();

        // First pass: build skill map
        for skill in skills {
            skill_map.insert(skill.id, skill);
        }

        // Second pass: validate parent references and build children map
        for skill in skill_map.values() {
            if let Some(parent_id) = skill.parent_id {
                if !skill_map.contains_key(&parent_id) {
                    return Err(ServiceError::InvalidSkillData(format!(
                        "Skill {} has invalid parent_id {}",
                        skill.id, parent_id
                    )));
                }
                children_map.entry(parent_id).or_default().push(skill.id);
            }
        }

        Ok(Self {
            skills: skill_map,
            children: children_map,
        })
    }

    /// Get a skill by ID
    pub fn get_skill(&self, id: u32) -> Result<&Skill> {
        self.skills.get(&id).ok_or(ServiceError::SkillNotFound(id))
    }

    /// Get skill name by ID
    pub fn get_skill_name(&self, id: u32) -> Result<String> {
        Ok(self.get_skill(id)?.name.clone())
    }

    /// Get all ancestor skills (parent chain) for a given skill
    /// Returns in order from immediate parent to root
    pub fn get_ancestors(&self, skill_id: u32) -> Result<Vec<u32>> {
        let mut ancestors = Vec::new();
        let mut current_id = skill_id;

        while let Some(parent_id) = self.get_skill(current_id)?.parent_id {
            ancestors.push(parent_id);
            current_id = parent_id;
        }

        Ok(ancestors)
    }

    /// Get all descendant skills (children, recursively) for a given skill
    pub fn get_descendants(&self, skill_id: u32) -> Vec<u32> {
        let mut descendants = Vec::new();
        self.collect_descendants(skill_id, &mut descendants);
        descendants
    }

    fn collect_descendants(&self, skill_id: u32, result: &mut Vec<u32>) {
        if let Some(children) = self.children.get(&skill_id) {
            for &child_id in children {
                result.push(child_id);
                self.collect_descendants(child_id, result);
            }
        }
    }

    /// Check if a skill exists
    pub fn has_skill(&self, id: u32) -> bool {
        self.skills.contains_key(&id)
    }

    /// Get all skills (for validation/debugging)
    pub fn all_skills(&self) -> Vec<&Skill> {
        self.skills.values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_graph() -> SkillGraph {
        let skills = vec![
            Skill {
                id: 1,
                name: "JavaScript".to_string(),
                parent_id: None,
            },
            Skill {
                id: 2,
                name: "TypeScript".to_string(),
                parent_id: Some(1),
            },
            Skill {
                id: 3,
                name: "React".to_string(),
                parent_id: Some(1),
            },
            Skill {
                id: 4,
                name: "Next.js".to_string(),
                parent_id: Some(3),
            },
        ];

        SkillGraph::from_skills(skills).expect("Failed to create test graph")
    }

    #[test]
    fn test_get_skill() {
        let graph = create_test_graph();
        let skill = graph.get_skill(2).expect("Should find TypeScript");
        assert_eq!(skill.name, "TypeScript");
    }

    #[test]
    fn test_get_ancestors() {
        let graph = create_test_graph();
        let ancestors = graph.get_ancestors(4).expect("Should get ancestors");
        assert_eq!(ancestors, vec![3, 1]); // React, then JavaScript
    }

    #[test]
    fn test_get_descendants() {
        let graph = create_test_graph();
        let descendants = graph.get_descendants(1);
        assert_eq!(descendants.len(), 3); // TypeScript, React, Next.js
        assert!(descendants.contains(&2));
        assert!(descendants.contains(&3));
        assert!(descendants.contains(&4));
    }

    #[test]
    fn test_invalid_parent() {
        let skills = vec![Skill {
            id: 1,
            name: "Test".to_string(),
            parent_id: Some(999), // Non-existent parent
        }];

        let result = SkillGraph::from_skills(skills);
        assert!(result.is_err());
    }

    #[test]
    fn original_hundred_entries_are_byte_for_byte_unchanged() {
        let starter = include_str!("../tests/fixtures/starter_skills.json");
        let current = include_str!("../skills.json");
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

    #[test]
    fn added_skills_are_listed_in_the_readme() {
        let current: Vec<Skill> = serde_json::from_str(include_str!("../skills.json")).unwrap();
        let readme = include_str!("../README.md");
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
