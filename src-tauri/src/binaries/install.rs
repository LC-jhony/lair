use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Mutex,
};

use super::{Error, manifest::Entry};

/// One install at a time. Two callers of the same package would delete each
/// other's work directory mid-download, so neither ever finishes.
static INSTALLS: Mutex<()> = Mutex::const_new(());

/// How many times one download is tried: the connection to the release host
/// drops now and then, and the partial file resumes where it stopped.
const ATTEMPTS: u32 = 3;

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

    let _installs = INSTALLS.lock().await;

    if dir.exists() {
        // Another caller installed it while this one waited for the lock.
        return Ok(());
    }

    let work = PathBuf::from(format!("{}.download", dir.display()));
    let file = work.join(&name);

    // The work directory survives a failed attempt, so the next one resumes
    // its download. One holding another archive is from an older build.
    if work.exists() && !file.exists() {
        tokio::fs::remove_dir_all(&work).await?;
    }
    tokio::fs::create_dir_all(&work).await?;

    let result = install_into(client, entry, dir, &file, progress).await;

    if result.is_ok() {
        let _ = tokio::fs::remove_dir_all(&work).await;
    } else {
        // Keep the partial download for the next attempt, but never a
        // half-extracted version: it would look installed.
        let _ = tokio::fs::remove_dir_all(dir).await;
    }

    result
}

async fn install_into(
    client: &reqwest::Client,
    entry: &Entry,
    dir: &Path,
    file: &Path,
    progress: impl Fn(u64, u64) + Send + Sync,
) -> Result<(), Error> {
    download(
        client,
        &entry.url,
        file,
        &entry.sha256,
        entry.size,
        progress,
    )
    .await?;

    let archive = file.to_path_buf();
    let target = dir.to_path_buf();

    let extraction = tokio::task::spawn_blocking(move || extract(&archive, &target)).await?;

    if extraction.is_err() {
        // The archive is verified: retrying an extraction that failed won't
        // get better by resuming it.
        let _ = tokio::fs::remove_file(file).await;
    }

    extraction
}

/// Downloads `url` to `file`, resuming a partial file and retrying a dropped
/// connection, and checks the whole file's SHA-256 at the end.
async fn download(
    client: &reqwest::Client,
    url: &str,
    file: &Path,
    sha256: &str,
    size: i64,
    progress: impl Fn(u64, u64),
) -> Result<(), Error> {
    let mut attempt = 1;

    loop {
        match fetch(client, url, file, sha256, size, &progress).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                // A checksum that doesn't match means the file is corrupt:
                // resuming it would keep failing.
                if matches!(error, Error::Checksum(_)) {
                    let _ = tokio::fs::remove_file(file).await;
                }

                if attempt == ATTEMPTS {
                    return Err(error);
                }

                log::warn!(
                    "download of {url} failed (attempt {attempt} of {ATTEMPTS}): {error}; retrying"
                );
                tokio::time::sleep(Duration::from_secs(u64::from(attempt))).await;
                attempt += 1;
            }
        }
    }
}

/// One attempt: a range request for what the partial file is missing (when
/// the server allows it), hashing from its start.
async fn fetch(
    client: &reqwest::Client,
    url: &str,
    file: &Path,
    sha256: &str,
    size: i64,
    progress: &impl Fn(u64, u64),
) -> Result<(), Error> {
    let mut hasher = Sha256::new();
    let mut done: u64 = 0;

    if let Ok(existing) = tokio::fs::metadata(file).await {
        if existing.len() > 0 {
            let mut reader = tokio::fs::File::open(file).await?;
            let mut buffer = vec![0u8; 1 << 20];

            loop {
                let read = reader.read(&mut buffer).await?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
                done += read as u64;
            }
        }

        // Larger than the published package: a leftover from something else.
        if size > 0 && existing.len() > size as u64 {
            let _ = tokio::fs::remove_file(file).await;
            hasher = Sha256::new();
            done = 0;
        }
    }

    // A complete file needs no request: just the checksum.
    if size > 0 && done == size as u64 {
        let digest = format!("{:x}", hasher.finalize());
        if digest.eq_ignore_ascii_case(sha256.trim()) {
            progress(done, done);
            return Ok(());
        }

        let _ = tokio::fs::remove_file(file).await;
        hasher = Sha256::new();
        done = 0;
    }

    let mut request = client.get(url);

    if done > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={done}-"));
    }

    let response = request.send().await?;
    let resumed = done > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;

    if done > 0 && !resumed {
        // The server sent the whole file: start the hash over.
        hasher = Sha256::new();
        done = 0;
    }

    if !response.status().is_success() {
        return Err(Error::Http(url.to_string(), response.status().as_u16()));
    }

    let total = if resumed {
        done + response
            .content_length()
            .unwrap_or_else(|| (size.max(0) as u64).saturating_sub(done))
    } else {
        response.content_length().unwrap_or(size.max(0) as u64)
    };

    let mut output = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(file)
        .await?;
    let mut stream = response.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        hasher.update(&chunk);
        output.write_all(&chunk).await?;
        done += chunk.len() as u64;
        progress(done, total);
    }

    output.flush().await?;
    drop(output);

    if total > 0 && done != total {
        return Err(Error::Incomplete(url.to_string(), done, total));
    }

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
    use std::{
        io::Write as _,
        sync::{Arc, Mutex},
    };

    use chrono::Utc;

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lair-install-test-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// A one-file tar.gz and its SHA-256, as the manifest publishes a package.
    fn package(content: &[u8]) -> (Vec<u8>, String) {
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "hello.txt", content)
            .expect("append");
        let tar = tar.into_inner().expect("tar");

        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&tar).expect("gzip");
        let data = gz.finish().expect("gzip");

        let sha = format!("{:x}", Sha256::digest(&data));
        (data, sha)
    }

    fn entry(url: String, sha256: String, size: usize) -> Entry {
        Entry {
            build: 1,
            url,
            sha256,
            size: size as i64,
            published: Utc::now(),
            prerelease: false,
            lts: false,
            yanked: Default::default(),
        }
    }

    /// A one-file HTTP server. With `cut_first`, the first response is cut in
    /// half (a dropped connection) and the following ones honor Range
    /// requests. Returns the URL and the Range header of every request.
    async fn flaky_server(data: Vec<u8>, cut_first: bool) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = ranges.clone();
        let body = Arc::new(data);

        tokio::spawn(async move {
            let mut first = cut_first;

            while let Ok((mut socket, _)) = listener.accept().await {
                let body = body.clone();
                let seen = seen.clone();
                let cut = std::mem::replace(&mut first, false);

                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0u8; 1024];

                    loop {
                        let read = socket.read(&mut buffer).await.unwrap_or(0);
                        if read == 0 {
                            return;
                        }
                        request.extend_from_slice(&buffer[..read]);
                        if request.windows(4).any(|window| window == b"\r\n\r\n") {
                            break;
                        }
                    }

                    let head = String::from_utf8_lossy(&request).to_string();
                    let range = head
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("range")
                                .then(|| value.trim().to_string())
                        })
                        .unwrap_or_default();
                    seen.lock().expect("ranges").push(range.clone());

                    let start = range
                        .strip_prefix("bytes=")
                        .and_then(|rest| rest.trim_end_matches('-').parse::<usize>().ok())
                        .unwrap_or(0);
                    let rest = &body[start..];

                    let head = if start > 0 {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                            rest.len(),
                            start,
                            body.len() - 1,
                            body.len()
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                    };
                    let _ = socket.write_all(head.as_bytes()).await;

                    let send = if cut { rest.len() / 2 } else { rest.len() };
                    let _ = socket.write_all(&rest[..send]).await;
                    let _ = socket.shutdown().await;
                });
            }
        });

        (format!("http://{addr}/package.tar.gz"), ranges)
    }

    #[tokio::test]
    async fn a_dropped_download_resumes_and_extracts() {
        let dir = scratch("resume");
        let content = b"hola desde el paquete";
        let (data, sha) = package(content);
        let size = data.len();
        let (url, ranges) = flaky_server(data, true).await;

        install(
            &reqwest::Client::new(),
            &entry(url, sha, size),
            &dir,
            |_, _| {},
        )
        .await
        .expect("installed across a dropped connection");

        assert_eq!(
            std::fs::read(dir.join("hello.txt")).expect("extracted"),
            content
        );

        let ranges = ranges.lock().expect("ranges").clone();
        assert_eq!(ranges[0], "", "the first request asks for everything");
        assert!(
            ranges[1].starts_with("bytes=") && ranges[1] != "bytes=-",
            "the retry resumes: {ranges:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_wrong_checksum_fails_and_leaves_nothing() {
        let dir = scratch("checksum");
        let (data, _) = package(b"x");
        let size = data.len();
        let (url, _) = flaky_server(data, false).await;

        let result = install(
            &reqwest::Client::new(),
            &entry(url, "0".repeat(64), size),
            &dir,
            |_, _| {},
        )
        .await;

        assert!(matches!(result, Err(Error::Checksum(_))), "{result:?}");
        assert!(!dir.exists(), "no half-extracted version is left");
        assert!(
            !PathBuf::from(format!("{}.download", dir.display()))
                .join("package.tar.gz")
                .exists(),
            "a corrupt archive is not kept"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Installs the newest published build of a package from a real channel:
    /// the whole download and extraction against the release host.
    fn installs_the_newest_of(channel: crate::binaries::manifest::Channel, package: &str) {
        use crate::binaries::manifest::{Source, platform};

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
        installs_the_newest_of(crate::binaries::manifest::Channel::Stable, "laravel-cli");
    }

    #[test]
    #[ignore = "downloads a package from the published manifest"]
    fn installs_from_the_experimental_channel() {
        installs_the_newest_of(crate::binaries::manifest::Channel::Experimental, "node");
    }
}
