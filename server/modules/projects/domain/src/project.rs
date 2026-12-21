use std::collections::BTreeMap;

use shared_domain::{ProjectChange, ProjectId, ProjectRole, UserId};

use crate::{ProjectDescription, ProjectInstructions, ProjectName};

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("project was changed since version {expected}")]
pub struct StaleProjectVersion {
    pub expected: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("user is already a member")]
pub struct AlreadyMember;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MemberChangeError {
    #[error("user is not a member")]
    NotMember,
    #[error("a project keeps at least one admin")]
    LastAdmin,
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
    ) -> Result<Vec<ProjectChange>, StaleProjectVersion> {
        if expected_version != self.version {
            return Err(StaleProjectVersion {
                expected: expected_version,
            });
        }
        let mut changes = Vec::new();
        if name != self.name {
            changes.push(ProjectChange::Name {
                old: self.name.as_str().to_owned(),
                new: name.as_str().to_owned(),
            });
        }
        if description != self.description {
            changes.push(ProjectChange::Description {
                old: self.description.as_str().to_owned(),
                new: description.as_str().to_owned(),
            });
        }
        if instructions != self.instructions {
            changes.push(ProjectChange::Instructions {
                old: self.instructions.as_str().to_owned(),
                new: instructions.as_str().to_owned(),
            });
        }
        self.name = name;
        self.description = description;
        self.instructions = instructions;
        Ok(changes)
    }

    pub fn find_role(&self, user: UserId) -> Option<ProjectRole> {
        self.members.get(&user).copied()
    }

    pub fn add_member(&mut self, user: UserId, role: ProjectRole) -> Result<(), AlreadyMember> {
        if self.members.contains_key(&user) {
            return Err(AlreadyMember);
        }
        self.members.insert(user, role);
        Ok(())
    }

    pub fn change_member_role(
        &mut self,
        user: UserId,
        role: ProjectRole,
    ) -> Result<ProjectRole, MemberChangeError> {
        let previous = self.find_role(user).ok_or(MemberChangeError::NotMember)?;
        if previous == ProjectRole::Admin && role != ProjectRole::Admin && self.is_sole_admin(user) {
            return Err(MemberChangeError::LastAdmin);
        }
        self.members.insert(user, role);
        Ok(previous)
    }

    pub fn remove_member(&mut self, user: UserId) -> Result<ProjectRole, MemberChangeError> {
        let previous = self.find_role(user).ok_or(MemberChangeError::NotMember)?;
        if previous == ProjectRole::Admin && self.is_sole_admin(user) {
            return Err(MemberChangeError::LastAdmin);
        }
        self.members.remove(&user);
        Ok(previous)
    }

    fn is_sole_admin(&self, user: UserId) -> bool {
        self.members
            .iter()
            .all(|(other, role)| *other == user || *role != ProjectRole::Admin)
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
        let changes = project
            .update_details(1, renamed, ProjectDescription::default(), instructions)
            .unwrap();
        assert_eq!(
            changes,
            vec![
                ProjectChange::Name {
                    old: "Q3 Launch".to_owned(),
                    new: "Q4 Launch".to_owned(),
                },
                ProjectChange::Instructions {
                    old: String::new(),
                    new: "Answer in Czech.".to_owned(),
                },
            ]
        );
        assert_eq!(project.name().as_str(), "Q4 Launch");
        assert_eq!(project.instructions().as_str(), "Answer in Czech.");
    }

    #[test]
    fn members_are_added_once_and_the_last_admin_stays() {
        let admin = UserId::new();
        let bob = UserId::new();
        let mut project = create_project(admin);

        project.add_member(bob, ProjectRole::Guest).unwrap();
        assert_eq!(project.add_member(bob, ProjectRole::Member), Err(AlreadyMember));
        assert_eq!(project.find_role(bob), Some(ProjectRole::Guest));

        assert_eq!(
            project.change_member_role(admin, ProjectRole::Member),
            Err(MemberChangeError::LastAdmin)
        );
        assert_eq!(project.remove_member(admin), Err(MemberChangeError::LastAdmin));
        assert_eq!(project.find_role(admin), Some(ProjectRole::Admin));

        assert_eq!(
            project.change_member_role(bob, ProjectRole::Admin),
            Ok(ProjectRole::Guest)
        );
        assert_eq!(
            project.change_member_role(admin, ProjectRole::Member),
            Ok(ProjectRole::Admin)
        );
        assert_eq!(project.remove_member(admin), Ok(ProjectRole::Member));
        assert_eq!(
            project.members().collect::<Vec<_>>(),
            vec![(bob, ProjectRole::Admin)]
        );

        assert_eq!(project.remove_member(admin), Err(MemberChangeError::NotMember));
        assert_eq!(
            project.change_member_role(admin, ProjectRole::Guest),
            Err(MemberChangeError::NotMember)
        );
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
