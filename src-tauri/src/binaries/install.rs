use std::{
    io,
    path::{Path, PathBuf},
};

use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use super::{Error, manifest::Entry};

/// Downloads `entry` into a work directory next to `dir`, verifies its
/// SHA-256 and unpacks it into `dir`, which must not exist yet.
/// `progress` receives the bytes downloaded so far and the total.
pub async fn install(
    client: &reqwest::Client,
    entry: &Entry,
    dir: &Path,
    progress: impl Fn(u64, u64) + Send + Sync,
) -> Result<(), Error> {
    if !entry.installable() {
        return Err(Error::Yanked(
            entry
                .yank_reason(entry.build)
                .unwrap_or("withdrawn")
                .to_string(),
        ));
    }

    if dir.exists() {
        return Err(Error::TargetExists(dir.display().to_string()));
    }

    if entry.sha256.trim().is_empty() {
        return Err(Error::MissingChecksum(entry.url.clone()));
    }

    let name = entry
        .url
        .split(|c| c == '?' || c == '#')
        .next()
        .unwrap_or("package")
        .rsplit('/')
        .next()
        .unwrap_or("package")
        .to_string();

    if !(name.ends_with(".tar.gz") || name.ends_with(".tgz") || name.ends_with(".zip")) {
        return Err(Error::Archive(name));
    }

    let work = PathBuf::from(format!("{}.download", dir.display()));

    if work.exists() {
        tokio::fs::remove_dir_all(&work).await?;
    }

    tokio::fs::create_dir_all(&work).await?;

    let result = install_into(client, entry, dir, &work, &name, progress).await;
    let _ = tokio::fs::remove_dir_all(&work).await;

    if result.is_err() {
        // Do not leave a half-extracted version behind: it would look installed.
        let _ = tokio::fs::remove_dir_all(dir).await;
    }

    result
}

async fn install_into(
    client: &reqwest::Client,
    entry: &Entry,
    dir: &Path,
    work: &Path,
    name: &str,
    progress: impl Fn(u64, u64) + Send + Sync,
) -> Result<(), Error> {
    let file = work.join(name);

    download(
        client,
        &entry.url,
        &file,
        &entry.sha256,
        entry.size,
        progress,
    )
    .await?;

    let archive = file.clone();
    let target = dir.to_path_buf();

    tokio::task::spawn_blocking(move || extract(&archive, &target)).await??;

    Ok(())
}

async fn download(
    client: &reqwest::Client,
    url: &str,
    file: &Path,
    sha256: &str,
    size: i64,
    progress: impl Fn(u64, u64),
) -> Result<(), Error> {
    let response = client.get(url).send().await?;

    if !response.status().is_success() {
        return Err(Error::Http(url.to_string(), response.status().as_u16()));
    }

    let total = response.content_length().unwrap_or(size.max(0) as u64);
    let mut stream = response.bytes_stream();
    let mut output = tokio::fs::File::create(file).await?;
    let mut hasher = Sha256::new();
    let mut done: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        hasher.update(&chunk);
        output.write_all(&chunk).await?;
        done += chunk.len() as u64;
        progress(done, total);
    }

    output.flush().await?;

    let digest = format!("{:x}", hasher.finalize());
    if !digest.eq_ignore_ascii_case(sha256.trim()) {
        return Err(Error::Checksum(file.display().to_string()));
    }

    Ok(())
}

fn extract(file: &Path, dir: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dir)?;

    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");

    if name.ends_with(".zip") {
        return extract_zip(file, dir);
    }

    let reader = std::fs::File::open(file)?;
    let decoder = flate2::read::GzDecoder::new(reader);
    let mut archive = tar::Archive::new(decoder);
    archive.unpack(dir)?;

    Ok(())
}

fn extract_zip(file: &Path, dir: &Path) -> Result<(), Error> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(file)?)?;

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;

        let Some(relative) = entry.enclosed_name() else {
            continue;
        };

        let target = dir.join(relative);

        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }

        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let mut output = std::fs::File::create(&target)?;
        io::copy(&mut entry, &mut output)?;

        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode))?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::binaries::manifest::{Channel, Source, platform};

    fn installs_the_newest_of(channel: Channel, package: &str) {
        let cache = std::env::temp_dir().join("lair-manifest-install-test");
        let source = Source::new(cache).expect("source");
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let manifest = runtime
            .block_on(source.fetch(channel))
            .expect("verified manifest");
        let platform = platform().expect("platform");
        let (version, entry) = manifest
            .versions(package, platform)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("{package} published for this platform"));

        let dir = std::env::temp_dir().join(format!("lair-install-test-{package}-{version}"));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("clean");
        }

        let client = reqwest::Client::new();
        runtime
            .block_on(install(&client, &entry, &dir, |_, _| {}))
            .expect("installed and checksum matched");

        let files = std::fs::read_dir(&dir).expect("dir").count();
        assert!(files > 0, "the archive extracted nothing");

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    #[ignore = "downloads a package from the published manifest"]
    fn installs_a_published_package() {
        installs_the_newest_of(Channel::Stable, "laravel-cli");
    }

    #[test]
    #[ignore = "downloads a package from the published manifest"]
    fn installs_from_the_experimental_channel() {
        installs_the_newest_of(Channel::Experimental, "node");
    }
}
