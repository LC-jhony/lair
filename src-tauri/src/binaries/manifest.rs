use std::{cmp::Ordering, collections::HashMap, fs, path::PathBuf, time::Duration};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

use super::Error;

pub const MANIFEST_BASE: &str = "https://github.com/LC-jhony/binaries/releases/download/manifest/";
pub const PUBLIC_KEY_B64: &str = "mLjQmjX4gYggbuFzwW235adZ4VW5Q4w7iDOGJ8zi6u4=";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Beta,
    Experimental,
}

impl Channel {
    pub fn parse(value: &str) -> Result<Self, Error> {
        match value {
            "" | "stable" => Ok(Self::Stable),
            "beta" => Ok(Self::Beta),
            "experimental" => Ok(Self::Experimental),
            other => Err(Error::Channel(other.to_string())),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
            Self::Experimental => "experimental",
        }
    }

    pub fn file(self) -> &'static str {
        match self {
            Self::Stable => "manifest.json",
            Self::Beta => "manifest-beta.json",
            Self::Experimental => "manifest-experimental.json",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub channel: Channel,
    pub serial: i64,
    pub generated: DateTime<Utc>,
    pub expires: DateTime<Utc>,
    /// package -> version -> platform
    pub packages: HashMap<String, HashMap<String, HashMap<String, Entry>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub build: u32,
    pub url: String,
    pub sha256: String,
    pub size: i64,
    pub published: DateTime<Utc>,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub lts: bool,
    #[serde(default)]
    pub yanked: HashMap<String, String>,
}

impl Entry {
    pub fn yank_reason(&self, build: u32) -> Option<&str> {
        self.yanked.get(&build.to_string()).map(String::as_str)
    }

    pub fn installable(&self) -> bool {
        self.yank_reason(self.build).is_none()
    }
}

impl Manifest {
    pub fn expired(&self, now: DateTime<Utc>) -> bool {
        now > self.expires
    }

    /// Versions of `package` published for `platform`, newest first.
    pub fn versions(&self, package: &str, platform: &str) -> Vec<(String, Entry)> {
        let mut versions: Vec<(String, Entry)> = self
            .packages
            .get(package)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|(version, platforms)| {
                        platforms
                            .get(platform)
                            .map(|entry| (version.clone(), entry.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        versions.sort_by(|a, b| compare_versions(&b.0, &a.0));
        versions
    }
}

/// Orders versions like 8.4.9 < 8.4.10, with a pre-release before its
/// release: 8.6.0RC1 < 8.6.0RC2 < 8.6.0.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let split = |value: &str| -> (Vec<u64>, String) {
        let numeric: String = value
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let suffix = value[numeric.len()..].to_lowercase();
        (
            numeric
                .split('.')
                .filter(|part| !part.is_empty())
                .filter_map(|part| part.parse().ok())
                .collect(),
            suffix,
        )
    };

    let (numbers_a, suffix_a) = split(a);
    let (numbers_b, suffix_b) = split(b);
    let length = numbers_a.len().max(numbers_b.len());

    for index in 0..length {
        let left = numbers_a.get(index).copied().unwrap_or(0);
        let right = numbers_b.get(index).copied().unwrap_or(0);
        if left != right {
            return left.cmp(&right);
        }
    }

    match (suffix_a.is_empty(), suffix_b.is_empty()) {
        (true, true) | (false, false) => suffix_a.cmp(&suffix_b),
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
    }
}

#[derive(Clone)]
pub struct Source {
    pub base: String,
    pub key: VerifyingKey,
    pub cache: PathBuf,
    http: reqwest::Client,
}

impl Source {
    pub fn new(cache: PathBuf) -> Result<Self, Error> {
        let raw = STANDARD
            .decode(PUBLIC_KEY_B64.trim())
            .map_err(|_| Error::PublicKey)?;
        let bytes: [u8; 32] = raw.try_into().map_err(|_| Error::PublicKey)?;
        let key = VerifyingKey::from_bytes(&bytes).map_err(|_| Error::PublicKey)?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            // A stalled connection fails instead of hanging the setup.
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(15))
            .user_agent(format!(
                "Lair/{} ({}; {})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            ))
            .build()?;

        Ok(Self {
            base: MANIFEST_BASE.to_string(),
            key,
            cache,
            http,
        })
    }

    /// Downloads, verifies and caches the channel's manifest.
    pub async fn fetch(&self, channel: Channel) -> Result<Manifest, Error> {
        let name = channel.file();
        let data = self.get(&format!("{}{name}", self.base)).await?;
        let signature = self.get(&format!("{}{name}.sig", self.base)).await?;
        let manifest = self.verify(&data, &signature, channel, true)?;
        self.save(channel, &data, &signature, manifest.serial);
        Ok(manifest)
    }

    /// Last accepted manifest for the channel, verified again but allowed to
    /// be expired (callers must check `expired` before installing).
    pub fn cached(&self, channel: Channel) -> Option<Manifest> {
        let name = channel.file();
        let data = fs::read(self.cache.join(name)).ok()?;
        let signature = fs::read(self.cache.join(format!("{name}.sig"))).ok()?;
        self.verify(&data, &signature, channel, false).ok()
    }

    fn verify(
        &self,
        data: &[u8],
        signature: &[u8],
        channel: Channel,
        fresh: bool,
    ) -> Result<Manifest, Error> {
        let text = std::str::from_utf8(signature)?.trim();
        let raw = STANDARD.decode(text).map_err(|_| Error::Signature)?;
        let signature = Signature::from_slice(&raw).map_err(|_| Error::Signature)?;
        self.key
            .verify(data, &signature)
            .map_err(|_| Error::Signature)?;

        let manifest: Manifest = serde_json::from_slice(data)?;

        if manifest.schema != 1 {
            return Err(Error::Schema(manifest.schema));
        }

        if manifest.channel != channel {
            return Err(Error::WrongChannel);
        }

        if !fresh {
            return Ok(manifest);
        }

        if manifest.expired(Utc::now()) {
            return Err(Error::Expired(manifest.expires));
        }

        let last = self.last_serial(channel);
        if manifest.serial < last {
            return Err(Error::Serial(manifest.serial, last));
        }

        Ok(manifest)
    }

    fn serial_file(&self, channel: Channel) -> PathBuf {
        self.cache.join(format!("{}.serial", channel.as_str()))
    }

    fn last_serial(&self, channel: Channel) -> i64 {
        fs::read_to_string(self.serial_file(channel))
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(0)
    }

    fn save(&self, channel: Channel, data: &[u8], signature: &[u8], serial: i64) {
        if fs::create_dir_all(&self.cache).is_err() {
            return;
        }

        let write = |name: &str, bytes: &[u8]| {
            let tmp = self.cache.join(format!("{name}.tmp"));
            if fs::write(&tmp, bytes).is_ok() {
                let _ = fs::rename(&tmp, self.cache.join(name));
            }
        };

        write(channel.file(), data);
        write(&format!("{}.sig", channel.file()), signature);
        write(
            &format!("{}.serial", channel.as_str()),
            format!("{serial}\n").as_bytes(),
        );
    }

    async fn get(&self, url: &str) -> Result<Vec<u8>, Error> {
        let response = self.http.get(url).send().await?;

        if !response.status().is_success() {
            return Err(Error::Http(url.to_string(), response.status().as_u16()));
        }

        Ok(response.bytes().await?.to_vec())
    }
}

pub fn platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("macos-arm64"),
        ("windows", "x86_64") => Some("windows-x64"),
        ("linux", "x86_64") => Some("linux-x64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::*;

    #[test]
    fn orders_versions() {
        assert_eq!(compare_versions("8.4.9", "8.4.10"), Ordering::Less);
        assert_eq!(compare_versions("8.6.0RC1", "8.6.0"), Ordering::Less);
        assert_eq!(compare_versions("8.6.0RC2", "8.6.0RC1"), Ordering::Greater);
        assert_eq!(compare_versions("22.14.0", "22.14.0"), Ordering::Equal);
    }

    #[test]
    #[ignore = "fetches the published manifest over the network"]
    fn fetches_and_verifies_the_published_manifest() {
        let cache = std::env::temp_dir().join("lair-manifest-test");
        let source = Source::new(cache).expect("source");
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let manifest = runtime
            .block_on(source.fetch(Channel::Stable))
            .expect("verified manifest");

        assert_eq!(manifest.schema, 1);
        assert!(!manifest.packages.is_empty());
    }
}
