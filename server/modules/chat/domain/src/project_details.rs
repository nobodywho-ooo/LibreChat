const MAX_NAME_CHARS: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 10_000;
const MAX_INSTRUCTIONS_CHARS: usize = 200_000;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProjectDetailsError {
    #[error("project name is empty")]
    NameEmpty,
    #[error("project name is longer than {MAX_NAME_CHARS} characters")]
    NameTooLong,
    #[error("project description is longer than {MAX_DESCRIPTION_CHARS} characters")]
    DescriptionTooLong,
    #[error("project instructions are longer than {MAX_INSTRUCTIONS_CHARS} characters")]
    InstructionsTooLong,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectName(String);

impl ProjectName {
    pub fn parse(raw: &str) -> Result<Self, ProjectDetailsError> {
        let name = raw.trim();
        if name.is_empty() {
            return Err(ProjectDetailsError::NameEmpty);
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(ProjectDetailsError::NameTooLong);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectDescription(String);

impl ProjectDescription {
    pub fn parse(raw: &str) -> Result<Self, ProjectDetailsError> {
        let description = raw.trim();
        if description.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(ProjectDetailsError::DescriptionTooLong);
        }
        Ok(Self(description.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectInstructions(String);

impl ProjectInstructions {
    pub fn parse(raw: &str) -> Result<Self, ProjectDetailsError> {
        if raw.chars().count() > MAX_INSTRUCTIONS_CHARS {
            return Err(ProjectDetailsError::InstructionsTooLong);
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_trimmed_and_must_be_non_empty_and_short() {
        assert_eq!(
            ProjectName::parse("  Q3 Launch ").map(|n| n.0),
            Ok("Q3 Launch".to_owned())
        );
        assert_eq!(ProjectName::parse("  "), Err(ProjectDetailsError::NameEmpty));
        assert_eq!(
            ProjectName::parse(&"a".repeat(101)),
            Err(ProjectDetailsError::NameTooLong)
        );
    }

    #[test]
    fn description_and_instructions_may_be_empty_but_not_too_long() {
        assert_eq!(ProjectDescription::parse("  "), Ok(ProjectDescription::default()));
        assert_eq!(
            ProjectDescription::parse(&"a".repeat(10_001)),
            Err(ProjectDetailsError::DescriptionTooLong)
        );
        assert_eq!(ProjectInstructions::parse(""), Ok(ProjectInstructions::default()));
        assert_eq!(
            ProjectInstructions::parse(&"a".repeat(200_001)),
            Err(ProjectDetailsError::InstructionsTooLong)
        );
    }
}
