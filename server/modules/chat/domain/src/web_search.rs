#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSource {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub highlights: Vec<String>,
    pub published: Option<String>,
}
