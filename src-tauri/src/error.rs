use serde::{Serialize, Serializer};

/// One error type for every command. It serializes to a plain message so the UI can show it.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Msg(String),
    #[error("Database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("Network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Keychain error: {0}")]
    Keyring(#[from] keyring::Error),
    #[error("File error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Data error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Window error: {0}")]
    Tauri(#[from] tauri::Error),
    #[error("Add your AI key in Settings to use this.")]
    NoKey,
    #[error("Monthly AI limit reached. Raise it in Settings to continue.")]
    Limit,
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

pub fn msg(s: impl Into<String>) -> AppError {
    AppError::Msg(s.into())
}
