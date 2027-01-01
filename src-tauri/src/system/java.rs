//! Finds installed Java versions.
//!
//! Detection on Linux and macOS is based on the usual locations and was not tested there; contributions are welcome.

use crate::features::logging::Logger;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The executable without a console window.
const JAVA_EXECUTABLE: &str = if cfg!(windows) { "javaw.exe" } else { "java" };

/// A Java executable and its major version, which is 0 when unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Installation {
    executable: PathBuf,
    major: u32,
}

/// Finds a Java executable: the given one if it exists, otherwise an installed one.
///
/// `required_major` is the version Minecraft asks for. This checks files and may run
/// Java, so call it on a blocking thread.
pub fn find_java_executable(java_path: Option<&str>, required_major: Option<u32>) -> Result<String, String> {
    if let Some(path) = java_path.map(str::trim).filter(|path| !path.is_empty()) {
        if Path::new(path).exists() {
            return Ok(path.to_string());
        }
        Logger::warn_global(&format!("Specified Java path does not exist: '{path}'. Attempting auto-detection."), None);
    }

    let installations = find_installations();
    let chosen = choose(&installations, required_major).ok_or_else(|| {
        let version = required_major.map_or_else(|| "Java".to_string(), |major| format!("Java {major}"));
        format!("Java not found. Please install {version} or specify the Java path in settings.")
    })?;

    if let Some(required) = required_major.filter(|required| *required != chosen.major) {
        Logger::warn_global(
            &format!("Minecraft asks for Java {required}, which was not found. Using Java {} instead.", chosen.major),
            None,
        );
    }

    Ok(chosen.executable.to_string_lossy().into_owned())
}

/// Prefers the required version, then the closest newer one. Otherwise the first, which is the user's default.
fn choose(installations: &[Installation], required_major: Option<u32>) -> Option<&Installation> {
    required_major
        .and_then(|required| {
            installations.iter().filter(|installation| installation.major >= required).min_by_key(|installation| installation.major)
        })
        .or_else(|| installations.first())
}

/// All installations: the one on the `PATH` first, then the others from new to old.
fn find_installations() -> Vec<Installation> {
    let on_path = std::env::var_os("PATH")
        .and_then(|path| {
            std::env::split_paths(&path)
                // Oracle's stub starts another process, whose output and exit code would be lost.
                .filter(|folder| !folder.ends_with(Path::new("Oracle").join("Java").join("javapath")))
                .map(|folder| folder.join(JAVA_EXECUTABLE))
                .find(|executable| executable.is_file())
        })
        // On Linux and macOS this is usually a link into the real installation.
        .map(|executable| if cfg!(windows) { executable } else { executable.canonicalize().unwrap_or(executable) });

    let mut others: Vec<Installation> = java_homes().iter().filter_map(|home| inspect(home.join("bin").join(JAVA_EXECUTABLE))).collect();

    others.sort_by_key(|installation| std::cmp::Reverse(installation.major));

    on_path.and_then(inspect).into_iter().chain(others).collect()
}

/// Folders that may contain a Java installation.
fn java_homes() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    let (roots, suffix) = (
        [
            "C:\\Program Files\\Java",
            "C:\\Program Files\\Eclipse Adoptium",
            "C:\\Program Files\\Microsoft",
            "C:\\Program Files\\Zulu",
            "C:\\Program Files (x86)\\Java",
        ],
        "",
    );

    #[cfg(target_os = "macos")]
    let (roots, suffix) = (["/Library/Java/JavaVirtualMachines"], "Contents/Home");

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let (roots, suffix) = (["/usr/lib/jvm", "/usr/java"], "");

    let installed = roots.iter().flat_map(|root| subfolders(Path::new(root))).map(|home| home.join(suffix));

    // The official launcher's own: runtime/<component>/<platform>/<component>.
    let bundled = launcher_runtime_folders().into_iter().flat_map(|root| subfolders(&root)).flat_map(|component| subfolders(&component));
    let bundled = bundled.flat_map(|platform| subfolders(&platform)).map(|home| {
        if cfg!(target_os = "macos") {
            home.join("jre.bundle/Contents/Home")
        } else {
            home
        }
    });

    bundled.chain(installed).collect()
}

fn launcher_runtime_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = crate::system::fs::mc_dir().map(|root| root.join("runtime")).into_iter().collect();

    if cfg!(windows) {
        folders.push("C:\\Program Files (x86)\\Minecraft Launcher\\runtime".into());
        folders.push("C:\\Program Files\\Minecraft Launcher\\runtime".into());

        // The Microsoft Store version.
        if let Some(local) = dirs::data_local_dir() {
            folders.push(local.join("Packages/Microsoft.4297127D64EC6_8wekyb3d8bbwe/LocalCache/Local/runtime"));
        }
    }

    folders
}

fn subfolders(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };

    entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect()
}

/// Determines the version of an executable, or `None` when it doesn't work.
fn inspect(executable: PathBuf) -> Option<Installation> {
    if !executable.is_file() {
        return None;
    }

    // Almost every installation states its version in a file, which is much faster than running it.
    let release = executable.parent().and_then(Path::parent).map(|home| home.join("release"));
    let stated = release.and_then(|release| std::fs::read_to_string(release).ok()).and_then(|release| release_version(&release));

    let major = match stated {
        Some(major) => major,
        None => run_version(&executable)?,
    };

    Some(Installation { executable, major })
}

/// Reads `JAVA_VERSION="21.0.3"` from an installation's `release` file.
fn release_version(release: &str) -> Option<u32> {
    let version = release.lines().find_map(|line| line.trim().strip_prefix("JAVA_VERSION="))?;

    Some(extract_java_version(&format!("version {version}"))).filter(|major| *major > 0)
}

fn run_version(executable: &Path) -> Option<u32> {
    let mut command = Command::new(executable);
    command.arg("-version");

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        command.creation_flags(0x0800_0000);
    }

    let output = command.output().ok().filter(|output| output.status.success())?;

    Some(extract_java_version(&format!("{}{}", String::from_utf8_lossy(&output.stderr), String::from_utf8_lossy(&output.stdout))))
}

fn extract_java_version(version_str: &str) -> u32 {
    use regex::Regex;
    let re = Regex::new(r#"version "(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:_(\d+))?"#).expect("the pattern is valid");
    if let Some(cap) = re.captures(version_str) {
        if let Some(major) = cap.get(1) {
            if let Ok(num) = major.as_str().parse::<u32>() {
                if num == 1 {
                    if let Some(minor) = cap.get(2) {
                        return minor.as_str().parse().unwrap_or(0);
                    }
                }
                return num;
            }
        }
    }
    0
}

pub fn auto_detect_java() -> Result<String, String> {
    find_java_executable(None, None)
}

/// Returns the maximum RAM available on the system in megabytes.
pub fn get_max_ram() -> Result<u32, String> {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    let total_memory = system.total_memory();

    u32::try_from(total_memory / (1024 * 1024)).map_err(|e| format!("Failed to get max RAM: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_the_required_version() {
        let installations: Vec<Installation> =
            [17, 25, 21, 8].map(|major| Installation { executable: format!("java{major}").into(), major }).into();
        let major = |required| choose(&installations, required).map(|installation| installation.major);

        assert_eq!(major(Some(21)), Some(21));
        assert_eq!(major(Some(16)), Some(17));
        assert_eq!(major(Some(26)), Some(17), "falls back to the default");
        assert_eq!(major(None), Some(17));
        assert_eq!(choose(&[], Some(21)), None);
    }

    #[test]
    fn reads_versions() {
        assert_eq!(release_version("IMPLEMENTOR=\"Eclipse\"\nJAVA_VERSION=\"21.0.3\"\n"), Some(21));
        assert_eq!(release_version("JAVA_VERSION=\"1.8.0_392\""), Some(8));
        assert_eq!(release_version("IMPLEMENTOR=\"Eclipse\""), None);
        assert_eq!(extract_java_version("openjdk version \"25\" 2025-09-16"), 25);
    }
}
