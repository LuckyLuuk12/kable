use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
};

use crate::{
    constants::LIBRARIES_DIR,
    integrations::minecraft::{
        rules::{os_name, rules_allow, RuleContext},
        versions::types::{DownloadArtifact, Library},
    },
    system::{download::FileDownload, fs},
};

pub struct LibraryResolver {
    pub mc_root: PathBuf,
    pub libraries_dir: PathBuf,
}

impl LibraryResolver {
    pub fn new() -> Result<Self, String> {
        let mc_root = fs::mc_dir()?;
        let libraries_dir = mc_root.join(LIBRARIES_DIR);

        Ok(Self { mc_root, libraries_dir })
    }

    pub fn resolve_classpath(&self, libs: &[Library]) -> Result<String, String> {
        let mut seen = HashSet::<PathBuf>::new();
        let mut entries = Vec::new();

        for lib in libs {
            if self.is_native_library(lib) || !self.is_allowed(lib) {
                continue;
            }

            let Some(path) = self.resolve_library_path(lib)? else {
                return Err(format!("Cannot resolve classpath path for library '{}'", lib.name.as_deref().unwrap_or("<unnamed>")));
            };

            Self::validate_relative_path(&path)?;

            let full_path = self.libraries_dir.join(&path);

            if seen.insert(full_path.clone()) {
                entries.push(full_path.to_string_lossy().into_owned());
            }
        }

        Ok(entries.join(if cfg!(windows) { ";" } else { ":" }))
    }

    /// Lists all library files these libraries need on this system.
    pub fn downloads(&self, libs: &[Library]) -> Result<Vec<FileDownload>, String> {
        let mut downloads = Vec::with_capacity(libs.len());

        for lib in libs {
            if self.is_native_library(lib) || !self.is_allowed(lib) {
                continue;
            }

            if let Some(download) = self.resolve_download(lib)? {
                downloads.push(download);
                continue;
            }

            // Installers generate some libraries themselves and leave their URL empty.
            let installed = self.resolve_library_path(lib)?.is_some_and(|path| self.libraries_dir.join(path).is_file());

            if !installed {
                return Err(format!(
                    "Library '{}' is missing and cannot be downloaded: it has no artifact URL or Maven repository URL and coordinates",
                    lib.name.as_deref().unwrap_or("<unnamed>")
                ));
            }
        }

        Ok(downloads)
    }

    fn resolve_library_path(&self, lib: &Library) -> Result<Option<PathBuf>, String> {
        if let Some(artifact) = self.get_artifact(lib) {
            if let Some(path) = &artifact.path {
                let path = PathBuf::from(path);
                Self::validate_relative_path(&path)?;
                return Ok(Some(path));
            }
        }

        if let Some(name) = &lib.name {
            let path = PathBuf::from(self.maven_to_path(name)?);
            Self::validate_relative_path(&path)?;
            return Ok(Some(path));
        }

        Ok(None)
    }

    /// Where to download a library, or `None` when the manifest doesn't say.
    fn resolve_download(&self, lib: &Library) -> Result<Option<FileDownload>, String> {
        if let Some(artifact) = self.get_artifact(lib) {
            if let (Some(url), Some(path)) = (artifact.url.as_ref().filter(|url| !url.is_empty()), &artifact.path) {
                let path = PathBuf::from(path);
                Self::validate_relative_path(&path)?;

                return Ok(Some(artifact.file_download(url.clone(), self.libraries_dir.join(path))));
            }
        }

        let (Some(repository_url), Some(name)) = (&lib.url, &lib.name) else {
            return Ok(None);
        };

        let relative_path = self.maven_to_path(name)?;
        Self::validate_relative_path(Path::new(&relative_path))?;

        let url = format!("{}/{relative_path}", repository_url.trim_end_matches('/'));

        Ok(Some(FileDownload { url, path: self.libraries_dir.join(relative_path), ..Default::default() }))
    }

    fn get_artifact<'a>(&self, lib: &'a Library) -> Option<&'a DownloadArtifact> {
        lib.downloads.as_ref()?.artifact.as_ref()
    }

    fn maven_to_path(&self, name: &str) -> Result<String, String> {
        let parts: Vec<&str> = name.split(':').collect();

        if parts.len() < 3 || parts.len() > 4 {
            return Err(format!("Invalid Maven library coordinates: '{}'", name));
        }

        let group = parts[0];
        let artifact = parts[1];
        let version = parts[2];

        if group.is_empty()
            || artifact.is_empty()
            || version.is_empty()
            || [group, artifact, version].iter().any(|part| part.contains('/') || part.contains('\\') || *part == "." || *part == "..")
        {
            return Err(format!("Invalid Maven library coordinates: '{}'", name));
        }

        let group_path = group.replace('.', "/");

        let file_name = match parts.get(3) {
            Some(classifier) if !classifier.is_empty() => {
                format!("{artifact}-{version}-{classifier}.jar")
            }
            Some(_) => {
                return Err(format!("Invalid Maven library classifier: '{}'", name));
            }
            None => format!("{artifact}-{version}.jar"),
        };

        Ok(format!("{group_path}/{artifact}/{version}/{file_name}"))
    }

    pub fn validate_relative_path(path: &Path) -> Result<(), String> {
        if path.as_os_str().is_empty()
            || path.is_absolute()
            || path.components().any(|component| matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(format!("Invalid library relative path: '{}'", path.display()));
        }

        Ok(())
    }

    fn is_allowed(&self, lib: &Library) -> bool {
        rules_allow(lib.rules.as_deref(), RuleContext::current())
    }

    fn is_native_library(&self, lib: &Library) -> bool {
        lib.natives.as_ref().is_some_and(|natives| natives.contains_key(os_name()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libraries_without_a_url_must_be_installed() {
        let folder = tempfile::tempdir().expect("a temporary folder can be created");
        let resolver = LibraryResolver { mc_root: folder.path().to_path_buf(), libraries_dir: folder.path().join("libraries") };
        let libraries: Vec<Library> = serde_json::from_value(serde_json::json!([
            { "name": "net.minecraftforge:forge:1.20.1-47.2.0:client", "downloads": { "artifact": {
                "url": "", "path": "net/minecraftforge/forge/1.20.1-47.2.0/forge-1.20.1-47.2.0-client.jar"
            } } }
        ]))
        .expect("the libraries are valid");

        assert!(resolver.downloads(&libraries).is_err_and(|error| error.contains("is missing")));

        let installed = resolver.libraries_dir.join("net/minecraftforge/forge/1.20.1-47.2.0");
        std::fs::create_dir_all(&installed).expect("the folder can be created");
        std::fs::write(installed.join("forge-1.20.1-47.2.0-client.jar"), "jar").expect("the file can be written");

        assert_eq!(resolver.downloads(&libraries), Ok(Vec::new()));
    }
}
