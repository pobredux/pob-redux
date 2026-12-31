use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("xml: {0}")]
    Xml(#[from] quick_xml::Error),
    #[error("base64: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("utf8: {0}")]
    Utf8(#[from] std::string::FromUtf8Error),
    #[error("backend: {0}")]
    Backend(String),
    #[error("invalid data: {0}")]
    InvalidData(String),
    #[error("{0}")]
    Refused(String),
    #[error("the native engine does not answer {0} yet")]
    NotNative(String),
}

pub type Result<T> = std::result::Result<T, Error>;
