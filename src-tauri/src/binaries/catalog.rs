use std::time::Duration;

use chrono::{DateTime, Utc};

use super::{
    manifest::{Channel, Manifest, Source},
    Error,
};

/// Keeps the manifest of the selected channel fresh in memory and on disk.
pub struct Catalog {
    source: Source,
    manifest: Option<(Channel, Manifest)>,
    checked_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
}

impl Catalog {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            manifest: None,
            checked_at: None,
            last_error: None,
        }
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Returns the channel's manifest, fetching it when older than `max_age`.
    /// Falls back to the cached copy when the network fails.
    pub async fn manifest(
        &mut self,
        channel: Channel,
        max_age: Duration,
    ) -> Result<Manifest, Error> {
        let fresh = self.checked_at.is_some_and(|at| {
            Utc::now().signed_duration_since(at)
                < chrono::Duration::from_std(max_age).unwrap_or_default()
        });

        if fresh {
            if let Some((loaded, manifest)) = &self.manifest {
                if *loaded == channel {
                    return Ok(manifest.clone());
                }
            }
        }

        match self.source.fetch(channel).await {
            Ok(manifest) => {
                self.manifest = Some((channel, manifest.clone()));
                self.checked_at = Some(Utc::now());
                self.last_error = None;
                Ok(manifest)
            }
            Err(error) => {
                self.last_error = Some(error.to_string());

                if let Some((loaded, manifest)) = &self.manifest {
                    if *loaded == channel {
                        return Ok(manifest.clone());
                    }
                }

                if let Some(manifest) = self.source.cached(channel) {
                    self.manifest = Some((channel, manifest.clone()));
                    return Ok(manifest);
                }

                Err(error)
            }
        }
    }
}
