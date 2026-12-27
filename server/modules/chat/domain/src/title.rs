const MAX_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Title(String);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum TitleError {
    #[error("title is empty")]
    Empty,
    #[error("title is longer than {MAX_CHARS} characters")]
    TooLong,
}

impl Title {
    pub fn parse(raw: &str) -> Result<Self, TitleError> {
        let title = raw.trim();
        if title.is_empty() {
            return Err(TitleError::Empty);
        }
        if title.chars().count() > MAX_CHARS {
            return Err(TitleError::TooLong);
        }
        Ok(Self(title.to_owned()))
    }

    pub fn parse_generated(raw: &str) -> Result<Self, TitleError> {
        let first_line = raw.trim().lines().next().unwrap_or_default();
        Self::parse(first_line.trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_and_rejects_empty_or_too_long_titles() {
        assert_eq!(
            Title::parse("  Trip to Prague ").map(|t| t.0),
            Ok("Trip to Prague".to_owned())
        );
        assert_eq!(Title::parse("   "), Err(TitleError::Empty));
        assert_eq!(Title::parse(&"a".repeat(201)), Err(TitleError::TooLong));
    }

    #[test]
    fn a_generated_title_keeps_the_first_line_without_quotes() {
        assert_eq!(
            Title::parse_generated("\"Trip to Prague\"\nHope this helps!").map(|t| t.0),
            Ok("Trip to Prague".to_owned())
        );
    }
}
