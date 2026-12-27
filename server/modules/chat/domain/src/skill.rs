use std::collections::HashMap;

use crate::{HarnessEntry, HarnessSpec, InvalidHarnessEntry};

const HARNESS_ENTRY: &str = "harness-entry";
const HARNESS_INPUTS: &str = "harness-inputs";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SkillError {
    #[error("the skill has no name")]
    MissingName,
    #[error("the skill has no description")]
    MissingDescription,
    #[error(transparent)]
    InvalidEntry(#[from] InvalidHarnessEntry),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    name: String,
    description: String,
    body: String,
    harness: Option<HarnessSpec>,
}

impl Skill {
    // A skill declares a harness through its metadata; its entry lives in the skill's folder.
    pub fn new(
        folder: &str,
        name: String,
        description: String,
        mut metadata: HashMap<String, String>,
        allowed_tools: Vec<String>,
        body: String,
    ) -> Result<Self, SkillError> {
        if name.trim().is_empty() {
            return Err(SkillError::MissingName);
        }
        if description.trim().is_empty() {
            return Err(SkillError::MissingDescription);
        }
        let harness = match metadata.remove(HARNESS_ENTRY) {
            Some(entry) => Some(HarnessSpec {
                name: name.clone(),
                description: description.clone(),
                inputs: metadata.remove(HARNESS_INPUTS).unwrap_or_default(),
                entry: HarnessEntry::parse(&format!("{folder}/{entry}"))?,
                guide: body.clone(),
                allowed_tools,
            }),
            None => None,
        };
        Ok(Self {
            name,
            description,
            body,
            harness,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    pub fn harness(&self) -> Option<&HarnessSpec> {
        self.harness.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_metadata(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn a_skill_with_an_entry_declares_a_harness_in_its_folder() {
        let skill = Skill::new(
            "hello",
            "hello".into(),
            "Greets.".into(),
            build_metadata(&[
                (HARNESS_ENTRY, "harness/main.py"),
                (HARNESS_INPUTS, "name (string)."),
            ]),
            vec!["web_search".into(), "run_bash".into()],
            "# How to run it".into(),
        )
        .unwrap();

        assert_eq!(
            skill.harness(),
            Some(&HarnessSpec {
                name: "hello".into(),
                description: "Greets.".into(),
                inputs: "name (string).".into(),
                entry: HarnessEntry::parse("hello/harness/main.py").unwrap(),
                guide: "# How to run it".into(),
                allowed_tools: vec!["web_search".into(), "run_bash".into()],
            })
        );
        assert_eq!(skill.body(), "# How to run it");
    }

    #[test]
    fn a_skill_without_an_entry_is_a_plain_skill() {
        let skill = Skill::new(
            "notes",
            "notes".into(),
            "Notes.".into(),
            HashMap::new(),
            Vec::new(),
            String::new(),
        )
        .unwrap();
        assert_eq!(skill.harness(), None);
    }

    #[test]
    fn a_skill_needs_a_name_a_description_and_an_entry_inside_its_folder() {
        let build = |name: &str, description: &str, entry: &str| {
            Skill::new(
                "x",
                name.into(),
                description.into(),
                build_metadata(&[(HARNESS_ENTRY, entry)]),
                Vec::new(),
                String::new(),
            )
        };
        assert_eq!(build(" ", "d", "main.py"), Err(SkillError::MissingName));
        assert_eq!(build("n", "", "main.py"), Err(SkillError::MissingDescription));
        assert_eq!(
            build("n", "d", "../escape.py"),
            Err(SkillError::InvalidEntry(InvalidHarnessEntry(
                "x/../escape.py".into()
            )))
        );
    }
}
