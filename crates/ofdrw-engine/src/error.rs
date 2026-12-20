//! Error and warning types for the OFD engine.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum OfdError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid OFD package: {0}")]
    InvalidPackage(String),
    #[error("ZIP archive error: {0}")]
    Zip(String),
    #[error("XML parse error: {0}")]
    Xml(String),
    #[error("Encrypted OFD document requires decryption credentials")]
    Encrypted,
    #[error("Page index {0} out of range (total: {1})")]
    PageOutOfRange(usize, usize),
    #[error("Resource not found: {0}")]
    NotFound(String),
    #[error("Image decode/encode error: {0}")]
    Image(String),
}

pub type Result<T> = std::result::Result<T, OfdError>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfdWarning {
    pub code: String,
    pub message: String,
}

impl OfdWarning {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}
