use std::{path::PathBuf, sync::Arc};

use object_store::{
    ObjectStore, ObjectStoreExt, PutPayload,
    aws::AmazonS3Builder,
    path::Path as ObjectPath,
};
use uuid::Uuid;

use crate::config::{MediaConfig, MediaConfig::Local as LocalConfig, MediaConfig::R2 as R2Config};

#[derive(Clone)]
pub struct MediaStore {
    backend: Backend,
}

#[derive(Clone)]
enum Backend {
    Local { dir: Arc<PathBuf> },
    R2 { store: Arc<dyn ObjectStore> },
}

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("could not read or write media: {0}")]
    Io(#[from] std::io::Error),
    #[error("object storage failed: {0}")]
    ObjectStore(#[from] object_store::Error),
    #[error("object storage is misconfigured: {0}")]
    Configuration(String),
}

impl MediaStore {
    pub async fn from_config(config: &MediaConfig) -> Result<Self, MediaError> {
        match config {
            LocalConfig { dir } => {
                tokio::fs::create_dir_all(dir).await?;
                Ok(Self {
                    backend: Backend::Local {
                        dir: Arc::new(dir.clone()),
                    },
                })
            }
            R2Config {
                endpoint,
                bucket,
                access_key_id,
                secret_access_key,
            } => {
                let store = AmazonS3Builder::new()
                    .with_endpoint(endpoint)
                    .with_region("auto")
                    .with_bucket_name(bucket)
                    .with_access_key_id(access_key_id)
                    .with_secret_access_key(secret_access_key)
                    .with_virtual_hosted_style_request(false)
                    .with_allow_http(endpoint.starts_with("http://"))
                    .build()
                    .map_err(|error| MediaError::Configuration(error.to_string()))?;
                Ok(Self {
                    backend: Backend::R2 {
                        store: Arc::new(store),
                    },
                })
            }
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(&self.backend, Backend::Local { .. })
    }

    pub fn is_not_found(error: &MediaError) -> bool {
        match error {
            MediaError::Io(error) => error.kind() == std::io::ErrorKind::NotFound,
            MediaError::ObjectStore(object_store::Error::NotFound { .. }) => true,
            _ => false,
        }
    }

    pub async fn put(&self, key: &str, bytes: &[u8]) -> Result<(), MediaError> {
        match &self.backend {
            Backend::Local { dir } => {
                let path = dir.join(key);
                let parent = path.parent().ok_or_else(|| {
                    MediaError::Io(std::io::Error::other("media object has no parent directory"))
                })?;
                tokio::fs::create_dir_all(parent).await?;
                let temporary = path.with_extension("uploading");
                tokio::fs::write(&temporary, bytes).await?;
                tokio::fs::rename(&temporary, &path).await?;
                Ok(())
            }
            Backend::R2 { store } => {
                store
                    .put(&ObjectPath::from(key), PutPayload::from(bytes.to_vec()))
                    .await?;
                Ok(())
            }
        }
    }

    pub async fn get(&self, key: &str) -> Result<Vec<u8>, MediaError> {
        match &self.backend {
            Backend::Local { dir } => Ok(tokio::fs::read(dir.join(key)).await?),
            Backend::R2 { store } => {
                let bytes = store.get(&ObjectPath::from(key)).await?.bytes().await?;
                Ok(bytes.to_vec())
            }
        }
    }

    pub async fn delete(&self, key: &str) -> Result<(), MediaError> {
        match &self.backend {
            Backend::Local { dir } => {
                match tokio::fs::remove_file(dir.join(key)).await {
                    Ok(()) => Ok(()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(error) => Err(error.into()),
                }
            }
            Backend::R2 { store } => {
                store.delete(&ObjectPath::from(key)).await?;
                Ok(())
            }
        }
    }
}

pub fn object_key(user_id: Uuid, attachment_id: Uuid) -> String {
    format!("users/{user_id}/{attachment_id}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    Webp,
    Gif,
}

impl ImageKind {
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Gif => "gif",
        }
    }
}

/// Detects the supported image formats from their magic bytes. SVG is
/// deliberately not supported because it can carry executable content.
pub fn detect_image(bytes: &[u8]) -> Option<ImageKind> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageKind::Png);
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return Some(ImageKind::Jpeg);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(ImageKind::Gif);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ImageKind::Webp);
    }
    None
}

pub fn declared_type_matches(declared: Option<&str>, detected: ImageKind) -> bool {
    let Some(declared) = declared else {
        return true;
    };
    let declared = declared
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if declared.is_empty() {
        return true;
    }
    match detected {
        ImageKind::Jpeg => declared == "image/jpeg" || declared == "image/jpg" || declared == "image/pjpeg",
        _ => declared == detected.content_type(),
    }
}

pub fn clean_original_name(name: Option<&str>) -> Option<String> {
    let name = name?;
    let name: String = name
        .chars()
        .filter(|character| !character.is_control() && *character != '\\' && *character != '/')
        .take(180)
        .collect();
    let name = name.trim().to_string();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_images_and_rejects_svg() {
        assert_eq!(
            detect_image(b"\x89PNG\r\n\x1a\nrest"),
            Some(ImageKind::Png)
        );
        assert_eq!(detect_image(b"\xff\xd8\xffrest"), Some(ImageKind::Jpeg));
        assert_eq!(detect_image(b"GIF89arest"), Some(ImageKind::Gif));
        assert_eq!(detect_image(b"RIFF1234WEBPrest"), Some(ImageKind::Webp));
        assert_eq!(detect_image(b"<svg></svg>"), None);
    }

    #[test]
    fn validates_declared_types() {
        assert!(declared_type_matches(Some("image/jpeg"), ImageKind::Jpeg));
        assert!(declared_type_matches(Some("image/jpg"), ImageKind::Jpeg));
        assert!(!declared_type_matches(Some("image/svg+xml"), ImageKind::Png));
        assert!(declared_type_matches(None, ImageKind::Webp));
    }

    #[test]
    fn strips_paths_from_original_names() {
        assert_eq!(
            clean_original_name(Some("../../evil\n.png")).as_deref(),
            Some("....evil.png")
        );
    }
}
