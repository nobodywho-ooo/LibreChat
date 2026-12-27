#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSource {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub highlights: Vec<String>,
    // As the search engine gives it, e.g. "Apr 10, 2025"; absent when it gives none.
    pub published: Option<String>,
}
