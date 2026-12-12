//! Composer is not in the binaries manifest: like Flock, the official phar is
//! downloaded from getcomposer.org into `<dataDir>/tools/composer.phar`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use super::Error;

pub const COMPOSER_URL: &str = "https://getcomposer.org/download/latest-stable/composer.phar";

/// Where the Composer phar lives.
pub fn phar(data_dir: &Path) -> PathBuf {
    data_dir.join("tools").join("composer.phar")
}

/// Composer's home (`COMPOSER_HOME`): global packages such as the Laravel
/// installer live here, inside Lair's data directory instead of `~/.composer`.
pub fn home(data_dir: &Path) -> PathBuf {
    data_dir.join("composer")
}

/// Downloads composer.phar unless it exists already. `progress` receives the
/// bytes downloaded so far and the total (0 when unknown).
pub async fn ensure(
    client: &reqwest::Client,
    data_dir: &Path,
    progress: impl Fn(u64, u64) + Send + Sync,
) -> Result<PathBuf, Error> {
    let path = phar(data_dir);

    if path.exists() {
        return Ok(path);
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let response = client.get(COMPOSER_URL).send().await?;

    if !response.status().is_success() {
        return Err(Error::Http(
            COMPOSER_URL.to_string(),
            response.status().as_u16(),
        ));
    }

    let total = response.content_length().unwrap_or(0);
    let mut stream = response.bytes_stream();
    let work = path.with_extension("phar.download");
    let mut file = tokio::fs::File::create(&work).await?;
    let mut done: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        file.write_all(&chunk).await?;
        done += chunk.len() as u64;
        progress(done, total);
    }

    file.flush().await?;
    drop(file);

    // A phar that is not PHP would break every composer call later.
    let head = fs::read(&work)?;
    if !head.starts_with(b"<?php")
        && !head
            .windows(b"<?php".len())
            .take(64)
            .any(|window| window == b"<?php")
    {
        let _ = fs::remove_file(&work);
        return Err(Error::Phar(COMPOSER_URL.to_string()));
    }

    tokio::fs::rename(&work, &path).await?;
    Ok(path)
}
