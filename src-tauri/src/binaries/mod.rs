pub mod catalog;
pub mod composer;
pub mod config;
pub mod install;
pub mod manifest;
pub mod shims;

use chrono::{DateTime, Utc};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the package manifest's signature doesn't verify")]
    Signature,
    #[error("the package manifest has schema {0} - update Lair")]
    Schema(u32),
    #[error("the package manifest is for another channel")]
    WrongChannel,
    #[error("the package manifest expired on {0}")]
    Expired(DateTime<Utc>),
    #[error("the package manifest is older than one already seen (serial {0} < {1})")]
    Serial(i64, i64),
    #[error("unknown channel {0:?} (stable, beta or experimental)")]
    Channel(String),
    #[error("invalid embedded manifest public key")]
    PublicKey,
    #[error("HTTP error fetching {0}: {1}")]
    Http(String, u16),
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("manifest JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid UTF-8 in signature")]
    Utf8(#[from] std::str::Utf8Error),
    #[error("unsupported platform")]
    Platform,
    #[error("{0} is not a .zip or .tar.gz")]
    Archive(String),
    #[error("the package manifest has no checksum for {0}")]
    MissingChecksum(String),
    #[error("checksum mismatch for {0}")]
    Checksum(String),
    #[error("the package has no installable build: {0}")]
    Yanked(String),
    #[error("the downloaded file is not a Composer phar: {0}")]
    Phar(String),
    #[error("the target directory already exists: {0}")]
    TargetExists(String),
    #[error("archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("background task failed: {0}")]
    Join(#[from] tokio::task::JoinError),
}
