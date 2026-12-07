use std::{env, fmt, path::PathBuf};

use reqwest::Url;

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub host: String,
    pub port: u16,
    pub public_base_url: String,
    pub secure_cookies: bool,
    pub mail: MailConfig,
    pub media: MediaConfig,
    pub max_upload_bytes: usize,
}

#[derive(Clone)]
pub enum MailConfig {
    Resend {
        api_key: String,
        from: String,
        reply_to: Option<String>,
    },
    Log,
}

#[derive(Clone)]
pub enum MediaConfig {
    R2 {
        endpoint: String,
        bucket: String,
        access_key_id: String,
        secret_access_key: String,
    },
    Local {
        dir: PathBuf,
    },
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("public_base_url", &self.public_base_url)
            .field("secure_cookies", &self.secure_cookies)
            .field(
                "mail",
                &match self.mail {
                    MailConfig::Resend { .. } => "resend",
                    MailConfig::Log => "log",
                },
            )
            .field(
                "media",
                &match self.media {
                    MediaConfig::R2 { .. } => "r2",
                    MediaConfig::Local { .. } => "local",
                },
            )
            .finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} must be set")]
    Missing(&'static str),
    #[error("{0} is invalid: {1}")]
    Invalid(&'static str, String),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let database_url =
            env::var("DATABASE_URL").map_err(|_| ConfigError::Missing("DATABASE_URL"))?;
        let host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
        let port = env::var("PORT")
            .unwrap_or_else(|_| "3000".into())
            .parse::<u16>()
            .map_err(|error| ConfigError::Invalid("PORT", error.to_string()))?;

        let raw_base = env::var("PUBLIC_BASE_URL").unwrap_or_else(|_| "http://localhost:3000".into());
        let public_base_url = normalize_base_url(&raw_base)?;
        let secure_cookies = public_base_url.starts_with("https://");

        let mail = match env::var("RESEND_API_KEY") {
            Ok(api_key) if !api_key.trim().is_empty() => {
                let from = env::var("MAIL_FROM").map_err(|_| ConfigError::Missing("MAIL_FROM"))?;
                if from.trim().is_empty() {
                    return Err(ConfigError::Missing("MAIL_FROM"));
                }
                MailConfig::Resend {
                    api_key,
                    from,
                    reply_to: env::var("MAIL_REPLY_TO")
                        .ok()
                        .filter(|value| !value.trim().is_empty()),
                }
            }
            _ => MailConfig::Log,
        };

        let media = media_config_from_env()?;
        let max_upload_bytes = env::var("MAX_UPLOAD_BYTES")
            .unwrap_or_else(|_| (8 * 1024 * 1024).to_string())
            .parse::<usize>()
            .map_err(|error| ConfigError::Invalid("MAX_UPLOAD_BYTES", error.to_string()))?;
        if !(1024..=50 * 1024 * 1024).contains(&max_upload_bytes) {
            return Err(ConfigError::Invalid(
                "MAX_UPLOAD_BYTES",
                "must be between 1024 and 52428800".into(),
            ));
        }

        Ok(Self {
            database_url,
            host,
            port,
            public_base_url,
            secure_cookies,
            mail,
            media,
            max_upload_bytes,
        })
    }

    pub fn public_url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.public_base_url.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }
}

fn normalize_base_url(raw: &str) -> Result<String, ConfigError> {
    let url = Url::parse(raw.trim()).map_err(|error| ConfigError::Invalid("PUBLIC_BASE_URL", error.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ConfigError::Invalid(
            "PUBLIC_BASE_URL",
            "must start with http:// or https://".into(),
        ));
    }
    if url.host_str().is_none() {
        return Err(ConfigError::Invalid(
            "PUBLIC_BASE_URL",
            "must include a host".into(),
        ));
    }
    if url.path() != "/" && !url.path().is_empty() {
        return Err(ConfigError::Invalid(
            "PUBLIC_BASE_URL",
            "must not include a path".into(),
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(ConfigError::Invalid(
            "PUBLIC_BASE_URL",
            "must not include a query or fragment".into(),
        ));
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

fn media_config_from_env() -> Result<MediaConfig, ConfigError> {
    let account_id = env::var("R2_ACCOUNT_ID").ok().filter(|v| !v.trim().is_empty());
    let endpoint = env::var("R2_ENDPOINT").ok().filter(|v| !v.trim().is_empty());
    let bucket = env::var("R2_BUCKET").ok().filter(|v| !v.trim().is_empty());
    let access_key_id = env::var("R2_ACCESS_KEY_ID")
        .ok()
        .filter(|v| !v.trim().is_empty());
    let secret_access_key = env::var("R2_SECRET_ACCESS_KEY")
        .ok()
        .filter(|v| !v.trim().is_empty());

    let any_r2 = account_id.is_some()
        || endpoint.is_some()
        || bucket.is_some()
        || access_key_id.is_some()
        || secret_access_key.is_some();

    if !any_r2 {
        return Ok(MediaConfig::Local {
            dir: env::var("MEDIA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("./data/media")),
        });
    }

    let endpoint = match (endpoint, account_id) {
        (Some(endpoint), _) => endpoint,
        (None, Some(account_id)) => {
            format!("https://{}.r2.cloudflarestorage.com", account_id.trim())
        }
        (None, None) => {
            return Err(ConfigError::Missing("R2_ENDPOINT or R2_ACCOUNT_ID"));
        }
    };
    let endpoint_url = Url::parse(&endpoint)
        .map_err(|error| ConfigError::Invalid("R2_ENDPOINT", error.to_string()))?;
    if !matches!(endpoint_url.scheme(), "http" | "https") {
        return Err(ConfigError::Invalid(
            "R2_ENDPOINT",
            "must start with http:// or https://".into(),
        ));
    }

    Ok(MediaConfig::R2 {
        endpoint: endpoint.trim_end_matches('/').to_string(),
        bucket: bucket.ok_or(ConfigError::Missing("R2_BUCKET"))?,
        access_key_id: access_key_id.ok_or(ConfigError::Missing("R2_ACCESS_KEY_ID"))?,
        secret_access_key: secret_access_key
            .ok_or(ConfigError::Missing("R2_SECRET_ACCESS_KEY"))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_public_urls() {
        assert_eq!(
            normalize_base_url("https://keep.example.com/").unwrap(),
            "https://keep.example.com"
        );
        assert!(normalize_base_url("ftp://keep.example.com").is_err());
        assert!(normalize_base_url("https://keep.example.com/app").is_err());
    }
}
