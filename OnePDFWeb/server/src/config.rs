//! Settings, from the environment, and secrets, from files.
//!
//! Nothing that names the identity provider or Base has a default: a default
//! issuer is a default that silently trusts somebody unintended, which is the
//! rule TensorActivity Base's own services follow (accounts/core/src/config.rs
//! there). Secrets are read from files named by `*_FILE` variables, never from
//! the environment itself, where `docker inspect` and every child process can
//! read them.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use crate::crypto::MasterKey;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} is not valid: {1}")]
    Invalid(&'static str, String),
    #[error("{0}: could not read {1}: {2}")]
    Unreadable(&'static str, String, std::io::Error),
}

pub struct Config {
    pub bind: SocketAddr,
    /// Where the site is, as a browser sees it: `https://tensoractivity.com`.
    pub public_origin: String,
    /// The app's path on that site: `/onepdf/`. Signing out returns here.
    pub app_path: String,
    /// Where nginx mounts this server: `/onepdf/api/`. The callback is under it.
    pub api_path: String,

    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,

    /// The machine user that meters usage in Base (`base:usage`).
    pub usage_client_id: String,
    pub usage_client_secret: String,
    /// The TensorActivity project, whose audience Base checks.
    pub base_project_id: String,
    /// Base's directory, through the provider's host: `.../api/directory`.
    pub directory_url: String,

    pub data_dir: PathBuf,
    pub master_key: MasterKey,
    /// The largest single PDF accepted, in bytes.
    pub max_file_bytes: u64,
    /// The domain the site-wide `ta_signed_in` cookie is set on, when the site
    /// is served from it. Unset on a development server, where it is host-only.
    pub site_cookie_domain: Option<String>,
    /// How long the provider lets a password stand: its
    /// `passwordCheckLifetime` (TensorActivity's bootstrap.sh: one year since
    /// 2026-10-03, at the owner's request; it was 30 days).
    pub sign_in_lifetime: Duration,
    /// Where files and thumbnails are kept (blobs.rs).
    pub storage: Storage,
}

/// `ONEPDF_STORAGE`: `disk` (the default, for development and the tests) or
/// `s3` (production, Backblaze B2, since 2026-10-08).
pub enum Storage {
    /// Under `data_dir/blobs`.
    Disk,
    S3(S3Config),
}

pub struct S3Config {
    /// `https://s3.us-east-005.backblazeb2.com`: the bucket's S3 endpoint.
    pub endpoint: String,
    /// `us-east-005`: what requests are signed for.
    pub region: String,
    pub bucket: String,
    /// Before every key: `onepdf/`, since the bucket is TensorActivity's.
    pub prefix: String,
    /// An application key that reaches this bucket only, with listFiles,
    /// readFiles, writeFiles and deleteFiles and nothing else.
    pub key_id: String,
    pub secret: String,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let public_origin = required("ONEPDF_PUBLIC_ORIGIN")?;
        let origin_ok = (public_origin.starts_with("https://") || public_origin.starts_with("http://")) && !public_origin.ends_with('/');
        if !origin_ok {
            return Err(ConfigError::Invalid(
                "ONEPDF_PUBLIC_ORIGIN",
                "an origin such as https://tensoractivity.com, no trailing slash".into(),
            ));
        }
        let app_path = path_setting("ONEPDF_APP_PATH", "/onepdf/")?;
        let api_path = path_setting("ONEPDF_API_PATH", "/onepdf/api/")?;

        let master_key = MasterKey::from_base64(&secret("ONEPDF_MASTER_KEY_FILE")?)
            .map_err(|error| ConfigError::Invalid("ONEPDF_MASTER_KEY_FILE", error.to_string()))?;

        Ok(Self {
            bind: optional("ONEPDF_BIND", "0.0.0.0:8080")
                .parse()
                .map_err(|_| ConfigError::Invalid("ONEPDF_BIND", "an address such as 0.0.0.0:8080".into()))?,
            public_origin,
            app_path,
            api_path,
            issuer: required("ONEPDF_ISSUER")?.trim_end_matches('/').to_owned(),
            client_id: required("ONEPDF_CLIENT_ID")?,
            client_secret: secret("ONEPDF_CLIENT_SECRET_FILE")?,
            usage_client_id: secret("ONEPDF_USAGE_CLIENT_ID_FILE")?,
            usage_client_secret: secret("ONEPDF_USAGE_CLIENT_SECRET_FILE")?,
            base_project_id: required("ONEPDF_BASE_PROJECT_ID")?,
            directory_url: required("ONEPDF_DIRECTORY_URL")?.trim_end_matches('/').to_owned(),
            data_dir: PathBuf::from(optional("ONEPDF_DATA_DIR", "/data")),
            master_key,
            max_file_bytes: optional("ONEPDF_MAX_FILE_BYTES", "100000000")
                .parse()
                .map_err(|_| ConfigError::Invalid("ONEPDF_MAX_FILE_BYTES", "a number of bytes".into()))?,
            site_cookie_domain: std::env::var("ONEPDF_SITE_COOKIE_DOMAIN").ok().filter(|v| !v.trim().is_empty()),
            sign_in_lifetime: Duration::from_secs(
                optional("ONEPDF_SIGN_IN_LIFETIME_DAYS", "365")
                    .parse::<u64>()
                    .map_err(|_| ConfigError::Invalid("ONEPDF_SIGN_IN_LIFETIME_DAYS", "a number of days".into()))?
                    * 24
                    * 60
                    * 60,
            ),
            storage: storage()?,
        })
    }

    /// Where the provider sends people back to after signing in.
    pub fn callback_url(&self) -> String {
        format!("{}{}auth/callback", self.public_origin, self.api_path)
    }

    /// Where signing out ends: the app's front page.
    pub fn signed_out_url(&self) -> String {
        format!("{}{}", self.public_origin, self.app_path)
    }

    /// Whether cookies may be sent over plain http: only for a development
    /// server on this machine.
    pub fn secure_cookies(&self) -> bool {
        self.public_origin.starts_with("https://")
    }
}

fn storage() -> Result<Storage, ConfigError> {
    match optional("ONEPDF_STORAGE", "disk").as_str() {
        "disk" => Ok(Storage::Disk),
        "s3" => {
            let endpoint = required("ONEPDF_S3_ENDPOINT")?.trim_end_matches('/').to_owned();
            if !endpoint.starts_with("https://") || endpoint["https://".len()..].contains('/') {
                return Err(ConfigError::Invalid("ONEPDF_S3_ENDPOINT", "an origin such as https://s3.us-east-005.backblazeb2.com".into()));
            }
            let prefix = optional("ONEPDF_S3_PREFIX", "onepdf/");
            if !crate::blobs::valid_prefix(&prefix) {
                return Err(ConfigError::Invalid("ONEPDF_S3_PREFIX", "letters, digits, - and _, in segments each ending in /".into()));
            }
            Ok(Storage::S3(S3Config {
                endpoint,
                region: required("ONEPDF_S3_REGION")?,
                bucket: required("ONEPDF_S3_BUCKET")?,
                prefix,
                key_id: secret("ONEPDF_S3_KEY_ID_FILE")?,
                secret: secret("ONEPDF_S3_SECRET_FILE")?,
            }))
        }
        other => Err(ConfigError::Invalid("ONEPDF_STORAGE", format!("disk or s3, not {other:?}"))),
    }
}

fn required(name: &'static str) -> Result<String, ConfigError> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value.trim().to_owned()),
        _ => Err(ConfigError::Missing(name)),
    }
}

fn optional(name: &'static str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn path_setting(name: &'static str, default: &str) -> Result<String, ConfigError> {
    let value = optional(name, default);
    if value.starts_with('/') && value.ends_with('/') {
        Ok(value)
    } else {
        Err(ConfigError::Invalid(name, "a path that starts and ends with /".into()))
    }
}

fn secret(name: &'static str) -> Result<String, ConfigError> {
    let path = required(name)?;
    let text = std::fs::read_to_string(&path).map_err(|error| ConfigError::Unreadable(name, path.clone(), error))?;
    let text = text.trim().to_owned();
    if text.is_empty() {
        return Err(ConfigError::Invalid(name, format!("{path} is empty")));
    }
    Ok(text)
}
