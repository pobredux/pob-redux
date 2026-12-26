use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("core: {0}")]
    Core(#[from] redux_core::Error),
    #[error("invalid pack: {0}")]
    InvalidPack(String),
}

pub type Result<T> = std::result::Result<T, Error>;
