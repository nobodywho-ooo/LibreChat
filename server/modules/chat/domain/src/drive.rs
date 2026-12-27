#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveItem {
    pub id: String,
    pub name: String,
    pub location: Option<String>,
    pub is_folder: bool,
    pub size: Option<i64>,
    pub modified_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DriveListing {
    pub items: Vec<DriveItem>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveUnavailable {
    NotConnected,
    ConsentMissing,
}
