//! The newest LunaTrack-LEAP release on GitHub, and the download of its model file.
//!
//! This is the only place where the backend goes online, and only when the user asks
//! for the model. The calls block, so they run on a blocking thread.

use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tracking::store::MAX_MODEL_BYTES;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// GitHub's answer about the newest release; it leaves out drafts and pre-releases.
const LATEST_API: &str = "https://api.github.com/repos/LunaTrack/LunaTrack-LEAP/releases/latest";

/// Where the files of every release are. An address elsewhere is refused.
const DOWNLOADS: &str = "https://github.com/LunaTrack/LunaTrack-LEAP/releases/download/";

const USER_AGENT: &str = concat!("LunaTrack/", env!("CARGO_PKG_VERSION"));

/// How long the answer about the release may take.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(15);

/// How long the whole file may take. It is about 8 MB, so this allows a very slow line.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

/// The largest answer read. A real one is a few kB.
const MAX_ANSWER_BYTES: u64 = 1024 * 1024;

/// Why the model couldn't be downloaded.
#[derive(Debug, Error)]
pub enum ReleaseError {
    #[error("there is no release yet")]
    NoRelease,

    #[error("GitHub can't be reached: {0}")]
    Unreachable(ureq::Error),

    /// The release is not one this app can take a model from.
    #[error("the newest release can't be used: {0}")]
    Unusable(&'static str),

    #[error("the downloaded file is damaged")]
    Damaged,
}

/// The newest release and its model file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeapRelease {
    /// The tag without its `v`, which is also the version inside the file.
    pub version: String,
    pub file_name: String,
    url: String,

    /// SHA-256 of the file as GitHub gives it, in lowercase hex.
    sha256: String,
}

/// The parts of GitHub's answer that are used.
#[derive(Deserialize)]
struct Answer {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,

    /// Such as `sha256:1fef...`.
    digest: Option<String>,
}

/// Where the releases are read from.
pub struct LeapReleases {
    agent: Agent,
    latest: String,
    downloads: String,
}

impl Default for LeapReleases {
    fn default() -> Self {
        Self::from(LATEST_API.to_owned(), DOWNLOADS.to_owned(), true)
    }
}

impl LeapReleases {
    /// Another server than GitHub, for tests: `BASE/latest`, and files below `BASE/`.
    pub fn at(base: &str) -> Self {
        Self::from(format!("{base}/latest"), format!("{base}/"), false)
    }

    fn from(latest: String, downloads: String, https_only: bool) -> Self {
        // The system's TLS and certificates, as in the browser.
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();

        let agent = Agent::config_builder()
            .tls_config(tls)
            .https_only(https_only)
            .user_agent(USER_AGENT)
            .build()
            .new_agent();

        Self {
            agent,
            latest,
            downloads,
        }
    }

    /// Asks for the newest release.
    pub fn latest(&self) -> Result<LeapRelease, ReleaseError> {
        let answer = self
            .get(&self.latest, ANSWER_TIMEOUT, MAX_ANSWER_BYTES)
            .map_err(|error| match error {
                ureq::Error::StatusCode(404) => ReleaseError::NoRelease,
                error => ReleaseError::Unreachable(error),
            })?;

        self.read_answer(&answer)
    }

    /// Downloads the model file of a release and checks that it arrived as it was uploaded.
    pub fn download(&self, release: &LeapRelease) -> Result<Vec<u8>, ReleaseError> {
        let bytes = self
            .get(&release.url, DOWNLOAD_TIMEOUT, MAX_MODEL_BYTES)
            .map_err(ReleaseError::Unreachable)?;

        let sha256: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();

        if sha256 != release.sha256 {
            return Err(ReleaseError::Damaged);
        }

        Ok(bytes)
    }

    fn get(&self, url: &str, timeout: Duration, limit: u64) -> Result<Vec<u8>, ureq::Error> {
        self.agent
            .get(url)
            .config()
            .timeout_global(Some(timeout))
            .build()
            .call()?
            .into_body()
            .with_config()
            .limit(limit)
            .read_to_vec()
    }

    /// Finds the model file in GitHub's answer. A release has exactly one, next to its
    /// licence files.
    fn read_answer(&self, answer: &[u8]) -> Result<LeapRelease, ReleaseError> {
        let Answer { tag_name, assets } = serde_json::from_slice(answer)
            .map_err(|_| ReleaseError::Unusable("the answer isn't one about a release"))?;

        let mut models = assets
            .into_iter()
            .filter(|asset| asset.name.ends_with(".onnx"));

        let (Some(model), None) = (models.next(), models.next()) else {
            return Err(ReleaseError::Unusable("it doesn't have one model file"));
        };

        if !model.browser_download_url.starts_with(&self.downloads) {
            return Err(ReleaseError::Unusable("its file is somewhere else"));
        }

        if model.size > MAX_MODEL_BYTES {
            return Err(ReleaseError::Unusable("its file is over 64 MB"));
        }

        let sha256 = model
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .ok_or(ReleaseError::Unusable("its file has no checksum"))?
            .to_ascii_lowercase();

        Ok(LeapRelease {
            version: tag_name.strip_prefix('v').unwrap_or(&tag_name).to_owned(),
            file_name: model.name,
            url: model.browser_download_url,
            sha256,
        })
    }
}
