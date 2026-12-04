use crate::domain::{GapAnalysis, LearningPath, LearningStep};
use crate::error::Result;
use crate::skill_graph::SkillGraph;
use std::collections::{HashMap, HashSet};

const DEFAULT_HOURS_PER_SKILL: u32 = 40;

pub fn generate_learning_path(gap: &GapAnalysis, skill_graph: &SkillGraph) -> Result<LearningPath> {
    let mut steps = Vec::new();
    let mut processed = HashSet::new();
    let mut skill_to_prereqs: HashMap<u32, Vec<u32>> = HashMap::new();

    // Build prerequisite map
    for skill_gap in &gap.missing_skills {
        if let Some(ref prereqs) = skill_gap.prerequisites {
            skill_to_prereqs.insert(skill_gap.skill_id, prereqs.clone());
        }
    }

    // Topological sort to order skills by prerequisites
    let ordered_skills = topological_sort(
        &gap.missing_skills
            .iter()
            .map(|g| g.skill_id)
            .collect::<Vec<_>>(),
        &skill_to_prereqs,
    );

    // Create learning steps in order
    for (order, skill_id) in ordered_skills.iter().enumerate() {
        if processed.insert(*skill_id) {
            let skill = skill_graph.get_skill(*skill_id)?;
            let prerequisites = skill_to_prereqs.get(skill_id).cloned();

            steps.push(LearningStep {
                skill_id: *skill_id,
                skill_name: skill.name.clone(),
                estimated_hours: DEFAULT_HOURS_PER_SKILL,
                order,
                prerequisites,
            });
        }
    }

    let total_hours = steps.len() as u32 * DEFAULT_HOURS_PER_SKILL;

    Ok(LearningPath {
        profile_id: gap.profile_id.clone(),
        steps,
        total_hours,
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

fn topological_sort(skills: &[u32], prereq_map: &HashMap<u32, Vec<u32>>) -> Vec<u32> {
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    let mut temp_mark = HashSet::new();

    fn visit(
        skill_id: u32,
        prereq_map: &HashMap<u32, Vec<u32>>,
        visited: &mut HashSet<u32>,
        temp_mark: &mut HashSet<u32>,
        result: &mut Vec<u32>,
    ) {
        if visited.contains(&skill_id) {
            return;
        }

        if temp_mark.contains(&skill_id) {
            // Cycle detected, but we'll handle gracefully
            return;
        }

        temp_mark.insert(skill_id);

        // Visit prerequisites first
        if let Some(prereqs) = prereq_map.get(&skill_id) {
            for &prereq in prereqs {
                visit(prereq, prereq_map, visited, temp_mark, result);
            }
        }

        temp_mark.remove(&skill_id);
        visited.insert(skill_id);
        result.push(skill_id);
    }

    for &skill_id in skills {
        if !visited.contains(&skill_id) {
            visit(
                skill_id,
                prereq_map,
                &mut visited,
                &mut temp_mark,
                &mut result,
            );
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Skill;
    use crate::domain::{Gap, GapAnalysis};
    use crate::skill_graph::SkillGraph;

    fn sample_gap_analysis() -> GapAnalysis {
        GapAnalysis {
            profile_id: "test-1".to_string(),
            missing_skills: vec![
                Gap {
                    skill_id: 1,
                    skill_name: "Programming".to_string(),
                    reason: "Prerequisite".to_string(),
                    prerequisites: None,
                },
                Gap {
                    skill_id: 2,
                    skill_name: "JavaScript".to_string(),
                    reason: "Prerequisite".to_string(),
                    prerequisites: Some(vec![1]),
                },
                Gap {
                    skill_id: 3,
                    skill_name: "TypeScript".to_string(),
                    reason: "Target skill".to_string(),
                    prerequisites: Some(vec![1, 2]),
                },
            ],
            timestamp: chrono::Utc::now().to_rfc3339(),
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
        ];
        SkillGraph::from_skills(skills).unwrap()
    }

    #[test]
    fn test_generate_learning_path() {
        let gap = sample_gap_analysis();
        let graph = sample_skill_graph();

        let path = generate_learning_path(&gap, &graph).unwrap();

        assert_eq!(path.steps.len(), 3);
        assert_eq!(path.total_hours, 3 * DEFAULT_HOURS_PER_SKILL);
    }

    #[test]
    fn test_learning_path_ordering() {
        let gap = sample_gap_analysis();
        let graph = sample_skill_graph();

        let path = generate_learning_path(&gap, &graph).unwrap();

        // Programming should come before JavaScript, JavaScript before TypeScript
        let prog_order = path.steps.iter().find(|s| s.skill_id == 1).unwrap().order;
        let js_order = path.steps.iter().find(|s| s.skill_id == 2).unwrap().order;
        let ts_order = path.steps.iter().find(|s| s.skill_id == 3).unwrap().order;

        assert!(prog_order < js_order);
        assert!(js_order < ts_order);
    }

    #[test]
    fn test_topological_sort() {
        let skills = vec![3, 2, 1];
        let mut prereq_map = HashMap::new();
        prereq_map.insert(2, vec![1]);
        prereq_map.insert(3, vec![1, 2]);

        let sorted = topological_sort(&skills, &prereq_map);

        let prog_pos = sorted.iter().position(|&x| x == 1).unwrap();
        let js_pos = sorted.iter().position(|&x| x == 2).unwrap();
        let ts_pos = sorted.iter().position(|&x| x == 3).unwrap();

        assert!(prog_pos < js_pos);
        assert!(js_pos < ts_pos);
    }
}
