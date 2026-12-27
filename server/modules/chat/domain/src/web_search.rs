#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WebSource {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub highlights: Vec<String>,
}
