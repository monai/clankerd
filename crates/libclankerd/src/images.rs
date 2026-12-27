//! The local image cache: pulling OCI images (linux/arm64) into a blob cache,
//! listing them, and resolving references to digests.
//!
//! Layout under the cache directory (all named under `clankerd`):
//!
//! * `blobs/sha256/<hex>`: layer blobs, exactly as the registry served them.
//! * `images/<hex>.json`: one [`ImageInfo`] per manifest digest `<hex>`.
//! * `bases/<hex>.ext4`: the built base disk of an image (see `rootdisk`).
//! * `tmp/`: scratch space (merged tars, partial downloads, partial bases).

use std::collections::BTreeSet;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use oci_client::client::{ClientConfig, ClientProtocol};
use oci_client::secrets::RegistryAuth;
use oci_client::{Client, Reference};
use serde::{Deserialize, Serialize};

use crate::digest::hex_of;
use crate::error::{Error, Result};

/// One layer of an image, in manifest order (oldest first).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerInfo {
    pub digest: String,
    pub media_type: String,
    /// Compressed size in bytes.
    pub size: u64,
}

/// A cached image. `id` is the digest of its linux/arm64 manifest, which is
/// what machines are pinned to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageInfo {
    /// `sha256:<hex>`.
    pub id: String,
    /// Canonical references that resolved to this image, e.g.
    /// `ghcr.io/monai/clankers:slim`.
    pub references: Vec<String>,
    pub layers: Vec<LayerInfo>,
    /// The image config JSON, as published.
    pub config: String,
    pub pulled: SystemTime,
}

impl ImageInfo {
    /// Sum of the compressed layer sizes.
    pub fn size(&self) -> u64 {
        self.layers.iter().map(|l| l.size).sum()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ImageStore {
    root: PathBuf,
    insecure_registries: Vec<String>,
}

impl ImageStore {
    pub fn open(root: &Path, insecure_registries: Vec<String>) -> Result<Self> {
        for sub in ["blobs/sha256", "images", "bases", "tmp"] {
            fs::create_dir_all(root.join(sub))?;
        }
        Ok(ImageStore {
            root: root.to_path_buf(),
            insecure_registries,
        })
    }

    pub fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn blob_path(&self, digest: &str) -> PathBuf {
        self.root.join("blobs/sha256").join(hex_of(digest))
    }

    pub fn base_disk_path(&self, id: &str) -> PathBuf {
        self.root.join("bases").join(format!("{}.ext4", hex_of(id)))
    }

    fn image_path(&self, id: &str) -> PathBuf {
        self.root
            .join("images")
            .join(format!("{}.json", hex_of(id)))
    }

    /// All cached images, newest pull first.
    pub fn list(&self) -> Result<Vec<ImageInfo>> {
        let mut out: Vec<_> = self.image_records("json")?.filter_map(Result::ok).collect();
        out.sort_by_key(|i| std::cmp::Reverse(i.pulled));
        Ok(out)
    }

    pub(crate) fn lock(&self) -> Result<crate::store::LifecycleLock> {
        crate::store::LifecycleLock::acquire(&self.root, true)
    }

    /// Finds a cached image by reference or local image ID.
    pub fn find(&self, reference: &str) -> Result<Option<ImageInfo>> {
        let images = self.list()?;
        Ok(match lookup(&images, reference)? {
            Some((image, _)) => Some(image.clone()),
            None => canonical_reference(reference)
                .ok()
                .and_then(|name| name.split_once('@').map(|(_, digest)| digest.to_owned()))
                .and_then(|digest| images.into_iter().find(|image| image.id == digest)),
        })
    }

    pub(crate) fn remove(&self, reference: &str, force: bool) -> Result<String> {
        let images = self.read_images("json")?;
        self.clean_removed(self.read_images("removed")?, &images)?;
        let (image, matched_reference) = lookup(&images, reference)?
            .ok_or_else(|| Error::not_found(format!("no such cached image: {reference}")))?;

        if image.references.len() > 1 {
            if let Some(matched_reference) = matched_reference {
                let mut remaining = image.clone();
                remaining
                    .references
                    .retain(|name| name != &matched_reference);
                self.write(&remaining)?;
                return Ok(image.id.clone());
            }
            if !force {
                return Err(Error::conflict(format!(
                    "image {} has multiple references; use --force with the image ID to remove them",
                    image.id
                )));
            }
        }

        let path = self.image_path(&image.id);
        fs::rename(&path, path.with_extension("removed"))?;
        self.clean_removed(vec![image.clone()], &self.read_images("json")?)?;
        Ok(image.id.clone())
    }

    fn read_images(&self, extension: &str) -> Result<Vec<ImageInfo>> {
        self.image_records(extension)?.collect()
    }

    fn image_records<'a>(
        &'a self,
        extension: &'a str,
    ) -> Result<impl Iterator<Item = Result<ImageInfo>> + 'a> {
        Ok(
            fs::read_dir(self.root.join("images"))?.filter_map(move |entry| {
                let path = match entry {
                    Ok(entry) => entry.path(),
                    Err(error) => return Some(Err(error.into())),
                };
                (path.extension().is_some_and(|ext| ext == extension))
                    .then(|| Ok(serde_json::from_slice(&fs::read(path)?)?))
            }),
        )
    }

    fn clean_removed(&self, removed: Vec<ImageInfo>, retained: &[ImageInfo]) -> Result<()> {
        if removed.is_empty() {
            return Ok(());
        }
        let used_layers: BTreeSet<_> = retained
            .iter()
            .flat_map(|image| image.layers.iter().map(|layer| layer.digest.as_str()))
            .collect();
        for image in removed {
            remove_if_present(&self.base_disk_path(&image.id))?;
            for layer in image.layers {
                if !used_layers.contains(layer.digest.as_str()) {
                    remove_if_present(&self.blob_path(&layer.digest))?;
                }
            }
            fs::remove_file(self.image_path(&image.id).with_extension("removed"))?;
        }
        Ok(())
    }

    /// Pulls `reference` (anonymous auth), downloading any missing layer blobs,
    /// and records it in the cache.
    pub fn pull(&self, reference: &str) -> Result<ImageInfo> {
        let removed = self.read_images("removed")?;
        if !removed.is_empty() {
            self.clean_removed(removed, &self.read_images("json")?)?;
        }
        let parsed: Reference = reference.parse().map_err(|e| {
            Error::invalid_parameter(format!("invalid image reference \"{reference}\": {e}"))
        })?;
        let canonical = parsed.whole();
        let info = block_on(self.pull_async(&parsed, &canonical))?;
        self.record(info)
    }

    async fn pull_async(&self, reference: &Reference, canonical: &str) -> Result<ImageInfo> {
        let unavailable = |what: &str, e: &dyn std::fmt::Display| {
            Error::unavailable(format!("{what} {canonical}: {e}"))
        };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::new(ClientConfig {
            protocol: if self.insecure_registries.is_empty() {
                ClientProtocol::Https
            } else {
                ClientProtocol::HttpsExcept(self.insecure_registries.clone())
            },
            platform_resolver: Some(Box::new(|entries| {
                entries
                    .iter()
                    .find(|e| {
                        e.platform.as_ref().is_some_and(|p| {
                            p.os.to_string() == "linux" && p.architecture.to_string() == "arm64"
                        })
                    })
                    .map(|e| e.digest.clone())
            })),
            ..Default::default()
        });
        let (manifest, digest, config) = client
            .pull_manifest_and_config(reference, &RegistryAuth::Anonymous)
            .await
            .map_err(|e| unavailable("pulling manifest of", &e))?;

        let mut layers = Vec::new();
        for layer in &manifest.layers {
            let path = self.blob_path(&layer.digest);
            let have = fs::metadata(&path).map(|m| m.len() as i64).ok();
            if have != Some(layer.size) {
                let part = path.with_extension(format!("part{}", std::process::id()));
                let file = tokio::fs::File::create(&part).await?;
                client
                    .pull_blob(reference, layer, file)
                    .await
                    .map_err(|e| unavailable(&format!("pulling layer {} of", layer.digest), &e))?;
                fs::rename(&part, &path)?;
            }
            layers.push(LayerInfo {
                digest: layer.digest.clone(),
                media_type: layer.media_type.clone(),
                size: layer.size.max(0) as u64,
            });
        }
        Ok(ImageInfo {
            id: digest,
            references: vec![canonical.to_owned()],
            layers,
            config,
            pulled: SystemTime::now(),
        })
    }

    /// Persists `info`, merging in the references of an existing record.
    fn record(&self, mut info: ImageInfo) -> Result<ImageInfo> {
        let path = self.image_path(&info.id);
        if let Ok(bytes) = fs::read(&path)
            && let Ok(old) = serde_json::from_slice::<ImageInfo>(&bytes)
        {
            let refs: BTreeSet<String> =
                old.references.into_iter().chain(info.references).collect();
            info.references = refs.into_iter().collect();
        }
        for other in self.list()? {
            if other.id != info.id && other.references.iter().any(|r| info.references.contains(r)) {
                let mut other = other;
                other.references.retain(|r| !info.references.contains(r));
                self.write(&other)?;
            }
        }
        self.write(&info)?;
        Ok(info)
    }

    fn write(&self, info: &ImageInfo) -> Result<()> {
        crate::store::write_atomic(
            &self.image_path(&info.id),
            &serde_json::to_vec_pretty(info)?,
        )
    }
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(fs::remove_dir_all(path)?),
        Ok(_) => Ok(fs::remove_file(path)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn lookup<'a>(
    images: &'a [ImageInfo],
    reference: &str,
) -> Result<Option<(&'a ImageInfo, Option<String>)>> {
    if let Some(image) = images.iter().find(|image| image.id == reference) {
        return Ok(Some((image, None)));
    }
    let hex = hex_of(reference);
    if hex.len() >= 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        let mut matches = images
            .iter()
            .filter(|image| hex_of(&image.id).starts_with(hex));
        if let Some(image) = matches.next() {
            if matches.next().is_some() {
                return Err(Error::invalid_parameter(format!(
                    "multiple images match id prefix {reference}; use a longer prefix"
                )));
            }
            return Ok(Some((image, None)));
        }
    }
    if let Ok(name) = canonical_reference(reference)
        && let Some(image) = images.iter().find(|image| image.references.contains(&name))
    {
        return Ok(Some((image, Some(name))));
    }
    Ok(None)
}

pub fn short_image_id<'a>(id: &'a str, ids: impl IntoIterator<Item = &'a str>) -> &'a str {
    let hex = hex_of(id);
    let shared = ids
        .into_iter()
        .filter(|other| *other != id)
        .map(|other| {
            hex.bytes()
                .zip(hex_of(other).bytes())
                .take_while(|(a, b)| a == b)
                .count()
        })
        .max()
        .map_or(12, |len| (len + 1).max(12));
    hex.get(..shared).unwrap_or(hex)
}

/// `name[:tag][@digest]` with registry and `library/` defaults filled in.
fn canonical_reference(reference: &str) -> std::result::Result<String, ()> {
    reference
        .parse::<Reference>()
        .map(|r| r.whole())
        .map_err(|_| ())
}

/// Runs a future on a private runtime; libclankerd's API is synchronous.
pub(crate) fn block_on<F: Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("building the tokio runtime")
        .block_on(f)
}
