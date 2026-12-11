use std::collections::BTreeMap;

use shared_domain::UserId;

use crate::{ProjectDescription, ProjectId, ProjectInstructions, ProjectName};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectRole {
    Admin,
    Member,
    Guest,
}

// What happens to a project's conversations when the project is deleted. Archiving
// the project together with its conversations is not a deletion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationsOnProjectDelete {
    Delete,
    Archive,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("project was changed since version {expected}")]
pub struct StaleProjectVersion {
    pub expected: i64,
}

#[derive(Debug, Clone)]
pub struct Project {
    id: ProjectId,
    created_by: UserId,
    name: ProjectName,
    description: ProjectDescription,
    instructions: ProjectInstructions,
    members: BTreeMap<UserId, ProjectRole>,
    version: i64,
}

impl Project {
    pub fn create(
        created_by: UserId,
        name: ProjectName,
        description: ProjectDescription,
        instructions: ProjectInstructions,
    ) -> Self {
        Self {
            id: ProjectId::new(),
            created_by,
            name,
            description,
            instructions,
            members: BTreeMap::from([(created_by, ProjectRole::Admin)]),
            version: 1,
        }
    }

    pub fn restore(
        id: ProjectId,
        created_by: UserId,
        name: ProjectName,
        description: ProjectDescription,
        instructions: ProjectInstructions,
        members: BTreeMap<UserId, ProjectRole>,
        version: i64,
    ) -> Self {
        Self {
            id,
            created_by,
            name,
            description,
            instructions,
            members,
            version,
        }
    }

    pub fn id(&self) -> ProjectId {
        self.id
    }

    pub fn created_by(&self) -> UserId {
        self.created_by
    }

    pub fn name(&self) -> &ProjectName {
        &self.name
    }

    pub fn description(&self) -> &ProjectDescription {
        &self.description
    }

    pub fn instructions(&self) -> &ProjectInstructions {
        &self.instructions
    }

    pub fn members(&self) -> impl Iterator<Item = (UserId, ProjectRole)> + '_ {
        self.members.iter().map(|(user, role)| (*user, *role))
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    pub fn update_details(
        &mut self,
        expected_version: i64,
        name: ProjectName,
        description: ProjectDescription,
        instructions: ProjectInstructions,
    ) -> Result<(), StaleProjectVersion> {
        if expected_version != self.version {
            return Err(StaleProjectVersion {
                expected: expected_version,
            });
        }
        self.name = name;
        self.description = description;
        self.instructions = instructions;
        Ok(())
    }

    pub fn find_role(&self, user: UserId) -> Option<ProjectRole> {
        self.members.get(&user).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_project(creator: UserId) -> Project {
        Project::create(
            creator,
            ProjectName::parse("Q3 Launch").unwrap(),
            ProjectDescription::default(),
            ProjectInstructions::default(),
        )
    }

    #[test]
    fn details_change_only_at_the_loaded_version() {
        let mut project = create_project(UserId::new());
        let renamed = ProjectName::parse("Q4 Launch").unwrap();

        assert_eq!(
            project.update_details(
                2,
                renamed.clone(),
                ProjectDescription::default(),
                ProjectInstructions::default()
            ),
            Err(StaleProjectVersion { expected: 2 })
        );
        assert_eq!(project.name().as_str(), "Q3 Launch");

        let instructions = ProjectInstructions::parse("Answer in Czech.").unwrap();
        project
            .update_details(1, renamed, ProjectDescription::default(), instructions)
            .unwrap();
        assert_eq!(project.name().as_str(), "Q4 Launch");
        assert_eq!(project.instructions().as_str(), "Answer in Czech.");
    }

    #[test]
    fn the_creator_becomes_the_only_admin() {
        let creator = UserId::new();
        let project = create_project(creator);

        assert_eq!(
            project.members().collect::<Vec<_>>(),
            vec![(creator, ProjectRole::Admin)]
        );
    }
}
