use crate::domain::{Gap, GapAnalysis, Profile};
use crate::error::Result;
use crate::skill_graph::SkillGraph;
use std::collections::HashSet;

pub fn analyze_gap(
    profile: &Profile,
    skill_graph: &SkillGraph,
    target_skills: &[u32],
) -> Result<GapAnalysis> {
    let current_skill_ids: HashSet<u32> = profile
        .current_skills
        .iter()
        .map(|us| us.skill_id)
        .collect();

    let mut missing_skills = Vec::new();
    let mut processed = HashSet::new();

    for &skill_id in target_skills {
        if current_skill_ids.contains(&skill_id) {
            continue;
        }

        // Get prerequisites for this skill
        let prerequisites = skill_graph.get_prerequisites(skill_id)?;

        // Check if we need to learn any prerequisites
        let missing_prereqs: Vec<u32> = prerequisites
            .iter()
            .filter(|&&p| !current_skill_ids.contains(&p))
            .copied()
            .collect();

        // Add prerequisites as gaps if not already processed
        for prereq_id in &missing_prereqs {
            if processed.insert(*prereq_id) {
                let prereq_skill = skill_graph.get_skill(*prereq_id)?;
                missing_skills.push(Gap {
                    skill_id: *prereq_id,
                    skill_name: prereq_skill.name.clone(),
                    reason: format!("Prerequisite for {}", skill_graph.get_skill(skill_id)?.name),
                    prerequisites: None,
                });
            }
        }

        // Add the target skill itself
        if processed.insert(skill_id) {
            let skill = skill_graph.get_skill(skill_id)?;
            missing_skills.push(Gap {
                skill_id,
                skill_name: skill.name.clone(),
                reason: "Target skill for goal".to_string(),
                prerequisites: if prerequisites.is_empty() {
                    None
                } else {
                    Some(prerequisites)
                },
            });
        }
    }

    Ok(GapAnalysis {
        profile_id: profile.id.clone(),
        missing_skills,
        timestamp: chrono::Utc::now().to_rfc3339(),
    })
}

pub fn add_skill_to_gap(
    gap: &mut GapAnalysis,
    skill_id: u32,
    skill_name: String,
    reason: String,
    skill_graph: &SkillGraph,
) -> Result<()> {
    // Check if skill already exists in gap
    if gap.missing_skills.iter().any(|g| g.skill_id == skill_id) {
        return Ok(());
    }

    // Get prerequisites
    let prerequisites = skill_graph.get_prerequisites(skill_id)?;

    gap.missing_skills.push(Gap {
        skill_id,
        skill_name,
        reason,
        prerequisites: if prerequisites.is_empty() {
            None
        } else {
            Some(prerequisites)
        },
    });
    gap.timestamp = chrono::Utc::now().to_rfc3339();

    Ok(())
}

pub fn remove_skill_from_gap(gap: &mut GapAnalysis, skill_id: u32) {
    gap.missing_skills.retain(|g| g.skill_id != skill_id);
    gap.timestamp = chrono::Utc::now().to_rfc3339();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Profile, Skill, SkillLevel, UserSkill};
    use crate::skill_graph::SkillGraph;

    fn sample_profile() -> Profile {
        Profile {
            id: "test-1".to_string(),
            name: "Test User".to_string(),
            current_skills: vec![
                UserSkill {
                    skill_id: 1,
                    level: SkillLevel::Intermediate,
                    experience_months: Some(12),
                },
                UserSkill {
                    skill_id: 2,
                    level: SkillLevel::Beginner,
                    experience_months: Some(6),
                },
            ],
            goal: "Learn TypeScript".to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        }
    }

    fn sample_skill_graph() -> SkillGraph {
        let skills = vec![
            Skill {
                id: 1,
                name: "Programming".to_string(),
                parent_id: None,
            },
            Skill {
                id: 2,
                name: "JavaScript".to_string(),
                parent_id: Some(1),
            },
            Skill {
                id: 3,
                name: "TypeScript".to_string(),
                parent_id: Some(2),
            },
            Skill {
                id: 4,
                name: "React".to_string(),
                parent_id: Some(2),
            },
        ];
        SkillGraph::from_skills(skills).unwrap()
    }

    #[test]
    fn test_analyze_gap_with_prerequisites() {
        let profile = sample_profile();
        let graph = sample_skill_graph();
        let target_skills = vec![3]; // TypeScript

        let gap = analyze_gap(&profile, &graph, &target_skills).unwrap();

        // Should identify TypeScript as missing (we have JS and Programming)
        assert_eq!(gap.missing_skills.len(), 1);
        assert!(gap.missing_skills.iter().any(|g| g.skill_id == 3));
    }

    #[test]
    fn test_analyze_gap_no_duplicates() {
        let profile = sample_profile();
        let graph = sample_skill_graph();
        let target_skills = vec![3, 4]; // TypeScript and React

        let gap = analyze_gap(&profile, &graph, &target_skills).unwrap();

        // Should have TypeScript and React, but no duplicates of shared prerequisites
        let skill_ids: Vec<u32> = gap.missing_skills.iter().map(|g| g.skill_id).collect();
        let unique_ids: HashSet<u32> = skill_ids.iter().copied().collect();
        assert_eq!(skill_ids.len(), unique_ids.len());
    }

    #[test]
    fn test_add_skill_to_gap() {
        let profile = sample_profile();
        let graph = sample_skill_graph();
        let target_skills = vec![3];

        let mut gap = analyze_gap(&profile, &graph, &target_skills).unwrap();
        let initial_count = gap.missing_skills.len();

        add_skill_to_gap(
            &mut gap,
            4,
            "React".to_string(),
            "User wants to learn React".to_string(),
            &graph,
        )
        .unwrap();

        assert_eq!(gap.missing_skills.len(), initial_count + 1);
        assert!(gap.missing_skills.iter().any(|g| g.skill_id == 4));
    }

    #[test]
    fn test_remove_skill_from_gap() {
        let profile = sample_profile();
        let graph = sample_skill_graph();
        let target_skills = vec![3, 4];

        let mut gap = analyze_gap(&profile, &graph, &target_skills).unwrap();
        let initial_count = gap.missing_skills.len();

        remove_skill_from_gap(&mut gap, 3);

        assert_eq!(gap.missing_skills.len(), initial_count - 1);
        assert!(!gap.missing_skills.iter().any(|g| g.skill_id == 3));
    }
}
