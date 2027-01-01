use std::path::{Path, PathBuf};

use crate::{
    integrations::minecraft::{
        libraries::LibraryResolver,
        rules::{os_name, rules_allow, RuleContext},
        versions::types::Library,
    },
    system::download::FileDownload,
};

pub struct NativeResolver {
    pub mc_root: PathBuf,
    pub natives_dir: PathBuf,
    pub libraries_dir: PathBuf,
}

impl NativeResolver {
    pub fn new() -> Result<Self, String> {
        let mc_root = crate::system::fs::mc_dir()?;

        let natives_dir = mc_root.join(crate::constants::NATIVES_DIR);
        let libraries_dir = mc_root.join(crate::constants::LIBRARIES_DIR);

        Ok(Self { mc_root, natives_dir, libraries_dir })
    }

    /// Lists the archives with the native libraries for this system.
    pub fn downloads(&self, libs: &[Library]) -> Result<Vec<FileDownload>, String> {
        let mut downloads: Vec<FileDownload> = Vec::new();

        for lib in libs {
            if !rules_allow(lib.rules.as_deref(), RuleContext::current()) {
                continue;
            }

            if let Some(download) = self.resolve_native_artifact(lib)? {
                if downloads.iter().all(|existing| existing.path != download.path) {
                    downloads.push(download);
                }
            }
        }

        Ok(downloads)
    }

    /// Extracts downloaded native archives for a version.
    pub async fn extract(&self, archives: &[FileDownload], version_id: &str) -> Result<PathBuf, String> {
        let target_dir = self.natives_dir.join(version_id);

        crate::system::fs::create_dir(&target_dir).await?;

        for archive in archives {
            self.extract_natives(&archive.path, &target_dir)?;
        }

        Ok(target_dir)
    }

    fn resolve_native_artifact(&self, lib: &Library) -> Result<Option<FileDownload>, String> {
        let Some(natives) = &lib.natives else {
            return Ok(None);
        };

        let Some(classifier) = natives.get(os_name()) else {
            return Ok(None);
        };

        let Some(downloads) = &lib.downloads else {
            return Ok(None);
        };

        let Some(classifiers) = &downloads.classifiers else {
            return Ok(None);
        };

        let Some(artifact) = classifiers.get(&classifier.replace("${arch}", if cfg!(target_pointer_width = "64") { "64" } else { "32" }))
        else {
            return Ok(None);
        };

        let Some(url) = &artifact.url else {
            return Ok(None);
        };

        let Some(path) = &artifact.path else {
            return Ok(None);
        };

        LibraryResolver::validate_relative_path(Path::new(path))?;

        Ok(Some(artifact.file_download(url.clone(), self.libraries_dir.join(path))))
    }

    fn extract_natives(&self, jar_path: &Path, target_dir: &Path) -> Result<(), String> {
        let file = std::fs::File::open(jar_path).map_err(|e| format!("Failed to open native jar {}: {e}", jar_path.display()))?;

        let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Failed to read native jar {}: {e}", jar_path.display()))?;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| format!("Zip read error in {}: {e}", jar_path.display()))?;

            if entry.is_dir() {
                continue;
            }

            let name = entry.name();

            if !Self::is_native_file(name) {
                continue;
            }

            let relative_path = Path::new(name);

            if relative_path.is_absolute()
                || relative_path.components().any(|component| matches!(component, std::path::Component::ParentDir))
            {
                return Err(format!("Unsafe path in native jar {}: {name}", jar_path.display()));
            }

            let out_path = target_dir.join(relative_path);

            // Natives are extracted per version and reused across launches.
            if std::fs::metadata(&out_path).is_ok_and(|metadata| metadata.is_file() && metadata.len() == entry.size()) {
                continue;
            }

            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create native directory {}: {e}", parent.display()))?;
            }

            let out_str = out_path.to_string_lossy();

            let mut outfile = std::fs::File::create(&out_path).map_err(|e| format!("Failed to write native {out_str}: {e}"))?;

            std::io::copy(&mut entry, &mut outfile).map_err(|e| format!("Failed to extract native {out_str}: {e}"))?;
        }

        Ok(())
    }

    fn is_native_file(path: &str) -> bool {
        path.ends_with(".dll") || path.ends_with(".so") || path.ends_with(".dylib")
    }
}
