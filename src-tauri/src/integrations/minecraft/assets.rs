use crate::integrations::minecraft::versions::types::McVersionManifest;
use crate::system::download::{self, FileDownload};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetIndexFile {
    pub objects: HashMap<String, AssetObject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

pub struct AssetResolver {
    pub mc_root: PathBuf,
    pub assets_dir: PathBuf,
}

impl AssetResolver {
    pub fn new() -> Result<Self, String> {
        let mc_root = crate::system::fs::mc_dir()?;
        let assets_dir = mc_root.join(crate::constants::ASSETS_DIR);

        Ok(Self { mc_root, assets_dir })
    }

    /// Loads the asset index, downloading it if needed, and lists all asset files.
    pub async fn downloads(&self, manifest: &McVersionManifest) -> Result<Vec<FileDownload>, String> {
        let asset_index = manifest.asset_index.as_ref().ok_or("Missing asset index")?;

        let index_id = asset_index.id.as_deref().unwrap_or("unknown");

        let index_path = self.index_path(index_id);

        let index = match (self.read_index(&index_path), &asset_index.url) {
            (Ok(index), _) => index,
            (Err(error), None) => return Err(error),
            // Missing or damaged.
            (Err(_), Some(url)) => {
                let index_file =
                    FileDownload { url: url.clone(), path: index_path.clone(), sha1: asset_index.sha1.clone(), ..Default::default() };

                // A damaged file may have no hash to tell it from a valid one.
                let _ = fs::remove_file(&index_path);
                download::ensure_files(vec![index_file]).await?;

                self.read_index(&index_path)?
            }
        };

        index
            .objects
            .into_values()
            .map(|object| {
                let (url, path) = self.resolve_asset(&object.hash)?;

                Ok(FileDownload { url, path, size: Some(object.size), sha1: Some(object.hash), ..Default::default() })
            })
            .collect()
    }

    fn resolve_asset(&self, hash: &str) -> Result<(String, PathBuf), String> {
        let prefix = hash
            .get(..2)
            .filter(|_| hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or_else(|| format!("The asset index contains an invalid hash: {hash:?}"))?;

        let url = format!("https://resources.download.minecraft.net/{}/{}", prefix, hash);

        let path = self.assets_dir.join("objects").join(prefix).join(hash);

        Ok((url, path))
    }

    fn index_path(&self, index_id: &str) -> PathBuf {
        self.assets_dir.join("indexes").join(format!("{index_id}.json"))
    }

    fn read_index(&self, path: &Path) -> Result<AssetIndexFile, String> {
        let data = fs::read_to_string(path).map_err(|e| format!("Failed to read asset index: {e}"))?;

        serde_json::from_str(&data).map_err(|e| format!("Invalid asset JSON: {e}"))
    }

    pub fn virtual_assets_path(&self) -> PathBuf {
        self.assets_dir.join("virtual")
    }
}
