//! Reads the dependency rules that mod loaders enforce from a mod jar's own metadata.

use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use api_types::profiles::LoaderKind;
use kable_macros::persistent_cache;
use reqwest::header::RANGE;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zip::ZipArchive;

use super::versions::RangeSyntax;

/// Jars nested deeper than this are ignored.
const MAX_NESTING: usize = 4;

/// Upper bound for a single file read from a jar, to stay safe with malformed archives.
const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;

/// First request size when reading a remote jar; covers the file list of most mods.
const REMOTE_TAIL_BYTES: u64 = 128 * 1024;

/// Upper bound for one request while reading a remote jar sequentially.
const REMOTE_MAX_CHUNK_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModMetadata {
    /// Mods in this jar, including bundled ones. Empty if the loader doesn't recognise the jar.
    pub provides: Vec<ProvidedMod>,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvidedMod {
    pub id: String,
    pub version: String,
    /// Bundled mods satisfy requirements, but the loader may prefer another copy over them.
    pub bundled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuleKind {
    /// The target has to be present in a matching version.
    Requires,
    /// The target may be absent, but has to match if present.
    RequiresIfPresent,
    /// The loader refuses to start with a matching target.
    Breaks,
    /// The loader only warns about a matching target.
    Discourages,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub kind: RuleKind,
    pub target: String,
    /// Alternatives, any of which may match. Empty means any version.
    pub ranges: Vec<String>,
    pub syntax: RangeSyntax,
}

/// Reads the metadata of a jar on disk.
pub fn read_local(path: &Path, loader: LoaderKind) -> Result<ModMetadata, String> {
    let file = std::fs::File::open(path).map_err(|error| format!("Failed to open {}: {error}", path.display()))?;

    read_jar(io::BufReader::new(file), loader, 0).map_err(|error| format!("Failed to read {}: {error}", path.display()))
}

/// Reads the metadata of a jar on Modrinth, downloading only the parts of the file it needs.
///
/// Published files never change, so the result is kept for a year.
#[persistent_cache(parent = "mod_metadata", ttl_secs = 31536000)]
pub async fn fetch_remote(url: String, size: u64, loader: LoaderKind) -> Result<ModMetadata, String> {
    tokio::task::spawn_blocking(move || {
        let reader = RemoteFile::open(&url, size).map_err(|error| format!("Failed to read {url}: {error}"))?;

        read_jar(reader, loader, 0).map_err(|error| format!("Failed to read {url}: {error}"))
    })
    .await
    .map_err(|error| format!("Reading mod metadata was interrupted: {error}"))?
}

fn read_jar<R: Read + Seek>(reader: R, loader: LoaderKind, depth: usize) -> Result<ModMetadata, String> {
    let mut jar = ZipArchive::new(reader).map_err(|error| error.to_string())?;

    let (mut metadata, nested) = match loader {
        LoaderKind::Vanilla => return Ok(ModMetadata::default()),
        LoaderKind::Fabric | LoaderKind::IrisFabric => read_fabric(&mut jar)?,
        LoaderKind::Quilt => match read_quilt(&mut jar)? {
            Some(result) => result,
            None => read_fabric(&mut jar)?,
        },
        LoaderKind::Forge => read_forge(&mut jar, &["META-INF/mods.toml"])?,
        LoaderKind::NeoForge => read_forge(&mut jar, &["META-INF/neoforge.mods.toml", "META-INF/mods.toml"])?,
    };

    if depth < MAX_NESTING {
        for path in nested {
            let Some(bytes) = read_entry(&mut jar, &path)? else { continue };

            // Bundled jars may be plain libraries. The loader skips bundled mods whose own rules
            // aren't met, so only what they provide matters.
            if let Ok(bundled) = read_jar(Cursor::new(bytes), loader, depth + 1) {
                metadata.provides.extend(bundled.provides.into_iter().map(|provided| ProvidedMod { bundled: true, ..provided }));
            }
        }
    }

    Ok(metadata)
}

fn read_entry<R: Read + Seek>(jar: &mut ZipArchive<R>, path: &str) -> Result<Option<Vec<u8>>, String> {
    let entry = match jar.by_name(path) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };

    let mut bytes = Vec::new();
    entry.take(MAX_ENTRY_BYTES).read_to_end(&mut bytes).map_err(|error| error.to_string())?;

    Ok(Some(bytes))
}

/// Reads a text file. Control characters become spaces, since loaders accept raw line breaks in
/// JSON strings and `serde_json` doesn't.
fn read_json<R: Read + Seek>(jar: &mut ZipArchive<R>, path: &str) -> Result<Option<Value>, String> {
    let Some(bytes) = read_entry(jar, path)? else { return Ok(None) };
    let text = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').replace(|c: char| c.is_control(), " ");

    serde_json::from_str(&text).map(Some).map_err(|error| format!("invalid {path}: {error}"))
}

/// The metadata of a jar, and the paths of the jars bundled in it.
type JarContents = (ModMetadata, Vec<String>);

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

/// Accepts both `"range"` and `["range", "range"]`.
fn string_list(value: &Value) -> Vec<String> {
    match value {
        Value::Array(values) => values.iter().filter_map(string).collect(),
        value => string(value).into_iter().collect(),
    }
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn read_fabric<R: Read + Seek>(jar: &mut ZipArchive<R>) -> Result<JarContents, String> {
    let Some(json) = read_json(jar, "fabric.mod.json")? else { return Ok(Default::default()) };

    // Dedicated-server mods are skipped by the loader on a client.
    if json.get("environment").and_then(Value::as_str) == Some("server") {
        return Ok(Default::default());
    }

    let version = json.get("version").and_then(string).unwrap_or_default();
    let ids = json.get("id").and_then(string).into_iter().chain(array(&json, "provides").iter().filter_map(string));
    let provides = ids.map(|id| ProvidedMod { id, version: version.clone(), bundled: false }).collect();

    let mut rules = Vec::new();

    for (key, kind) in [("depends", RuleKind::Requires), ("breaks", RuleKind::Breaks), ("conflicts", RuleKind::Discourages)] {
        for (target, ranges) in json.get(key).and_then(Value::as_object).into_iter().flatten() {
            rules.push(Rule { kind, target: target.clone(), ranges: string_list(ranges), syntax: RangeSyntax::Fabric });
        }
    }

    let nested = array(&json, "jars").iter().filter_map(|jar| jar.get("file").and_then(string)).collect();

    Ok((ModMetadata { provides, rules }, nested))
}

fn read_quilt<R: Read + Seek>(jar: &mut ZipArchive<R>) -> Result<Option<JarContents>, String> {
    let Some(json) = read_json(jar, "quilt.mod.json")? else { return Ok(None) };
    let Some(root) = json.get("quilt_loader") else { return Ok(None) };

    let version = root.get("version").and_then(string).unwrap_or_default();
    let mut provides = Vec::new();

    if let Some(id) = root.get("id").and_then(string) {
        provides.push(ProvidedMod { id, version: version.clone(), bundled: false });
    }

    for provided in array(root, "provides") {
        if let Some(id) = string(provided).or_else(|| provided.get("id").and_then(string)) {
            let version = provided.get("version").and_then(string).unwrap_or_else(|| version.clone());
            provides.push(ProvidedMod { id: quilt_mod_id(&id), version, bundled: false });
        }
    }

    let mut rules = Vec::new();

    for (key, kind) in [("depends", RuleKind::Requires), ("breaks", RuleKind::Breaks)] {
        for dependency in array(root, key) {
            let Some(id) = string(dependency).or_else(|| dependency.get("id").and_then(string)) else { continue };

            // `unless` makes a rule depend on other mods, which this model can't express.
            if dependency.get("unless").is_some() {
                continue;
            }

            let optional = dependency.get("optional").and_then(Value::as_bool).unwrap_or(false);
            let kind = if optional && kind == RuleKind::Requires { RuleKind::RequiresIfPresent } else { kind };
            let ranges = dependency.get("versions").map(quilt_ranges).unwrap_or_default();

            rules.push(Rule { kind, target: quilt_mod_id(&id), ranges, syntax: RangeSyntax::Fabric });
        }
    }

    let nested = array(root, "jars").iter().filter_map(string).collect();

    Ok(Some((ModMetadata { provides, rules }, nested)))
}

/// Quilt allows `maven.group:mod_id`.
fn quilt_mod_id(id: &str) -> String {
    id.rsplit_once(':').map_or(id, |(_, id)| id).to_string()
}

fn quilt_ranges(versions: &Value) -> Vec<String> {
    match versions {
        Value::Object(map) => match (map.get("any"), map.get("all")) {
            (Some(any), _) => string_list(any),
            (None, Some(all)) => vec![string_list(all).join(" ")],
            (None, None) => Vec::new(),
        },
        versions => string_list(versions),
    }
}

fn read_forge<R: Read + Seek>(jar: &mut ZipArchive<R>, paths: &[&str]) -> Result<JarContents, String> {
    let mut metadata = ModMetadata::default();

    for path in paths {
        let Some(bytes) = read_entry(jar, path)? else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let table: toml::Table = text
            .trim_start_matches('\u{feff}')
            .parse()
            .map_err(|error: toml::de::Error| format!("invalid {path}: {}", error.message()))?;
        let jar_version = manifest_version(jar)?;

        metadata = parse_forge(&table, jar_version.as_deref());
        break;
    }

    let nested = read_json(jar, "META-INF/jarjar/metadata.json")?
        .map(|json| array(&json, "jars").iter().filter_map(|jar| jar.get("path").and_then(string)).collect())
        .unwrap_or_default();

    Ok((metadata, nested))
}

fn parse_forge(table: &toml::Table, jar_version: Option<&str>) -> ModMetadata {
    let mut metadata = ModMetadata::default();
    let text = |table: &toml::Table, key: &str| table.get(key).and_then(toml::Value::as_str).map(str::to_string);
    let tables = |value: Option<&toml::Value>| -> Vec<toml::Table> {
        value.and_then(toml::Value::as_array).into_iter().flatten().filter_map(|value| value.as_table().cloned()).collect()
    };

    for entry in tables(table.get("mods")) {
        let Some(id) = text(&entry, "modId") else { continue };
        let version = text(&entry, "version").unwrap_or_default().replace("${file.jarVersion}", jar_version.unwrap_or_default());

        metadata.provides.push(ProvidedMod { id, version, bundled: false });
    }

    for dependencies in table.get("dependencies").and_then(toml::Value::as_table).into_iter().flat_map(toml::Table::values) {
        for dependency in tables(Some(dependencies)) {
            let Some(target) = text(&dependency, "modId") else { continue };

            if text(&dependency, "side").is_some_and(|side| side.eq_ignore_ascii_case("server")) {
                continue;
            }

            // NeoForge uses `type`, Forge (and old NeoForge) uses `mandatory`.
            let kind = match text(&dependency, "type").map(|kind| kind.to_lowercase()).as_deref() {
                Some("optional") => RuleKind::RequiresIfPresent,
                Some("incompatible") => RuleKind::Breaks,
                Some("discouraged") => RuleKind::Discourages,
                Some(_) => RuleKind::Requires,
                None if dependency.get("mandatory").and_then(toml::Value::as_bool) == Some(false) => RuleKind::RequiresIfPresent,
                None => RuleKind::Requires,
            };
            let ranges = text(&dependency, "versionRange").filter(|range| !range.trim().is_empty()).into_iter().collect();

            metadata.rules.push(Rule { kind, target, ranges, syntax: RangeSyntax::Maven });
        }
    }

    metadata
}

fn manifest_version<R: Read + Seek>(jar: &mut ZipArchive<R>) -> Result<Option<String>, String> {
    let Some(bytes) = read_entry(jar, "META-INF/MANIFEST.MF")? else { return Ok(None) };

    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .find_map(|line| line.strip_prefix("Implementation-Version:"))
        .map(|version| version.trim().to_string()))
}

/// Seekable view of a file on a server, fetched in chunks with HTTP range requests.
struct RemoteFile {
    client: reqwest::blocking::Client,
    url: String,
    size: u64,
    position: u64,
    chunks: Vec<(u64, Vec<u8>)>,
    next_chunk_bytes: u64,
}

impl RemoteFile {
    /// Fetches the end of the file right away, since that is where a jar lists its contents.
    fn open(url: &str, size: u64) -> io::Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(concat!("Kable/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(io::Error::other)?;
        let mut file = Self { client, url: url.to_string(), size, position: 0, chunks: Vec::new(), next_chunk_bytes: REMOTE_TAIL_BYTES };

        // Small jars are fetched whole.
        let tail = if size <= REMOTE_TAIL_BYTES * 2 { size } else { REMOTE_TAIL_BYTES };
        file.fetch(size - tail, tail)?;

        Ok(file)
    }

    fn fetch(&mut self, start: u64, length: u64) -> io::Result<()> {
        if length == 0 {
            return Ok(());
        }

        let response = self
            .client
            .get(&self.url)
            .header(RANGE, format!("bytes={start}-{}", start + length - 1))
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
            .map_err(io::Error::other)?;
        let partial = response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let bytes = response.bytes().map_err(io::Error::other)?;

        // A server without range support sends the whole file.
        let (start, expected) = if partial { (start, length) } else { (0, self.size) };

        if bytes.len() as u64 != expected {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the server sent an unexpected amount of data"));
        }

        self.chunks.push((start, bytes.into()));

        Ok(())
    }

    /// The already fetched bytes from the current position onwards.
    fn available(&self) -> Option<&[u8]> {
        self.chunks.iter().find_map(|(start, bytes)| {
            let offset = usize::try_from(self.position.checked_sub(*start)?).ok()?;

            bytes.get(offset..).filter(|bytes| !bytes.is_empty())
        })
    }
}

impl Read for RemoteFile {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.size || buffer.is_empty() {
            return Ok(0);
        }

        if self.available().is_none() {
            // Never fetch beyond the start of a chunk that is already here.
            let end = self.chunks.iter().map(|(start, _)| *start).filter(|start| *start > self.position).min().unwrap_or(self.size);
            let length = self.next_chunk_bytes.min(end - self.position);

            self.fetch(self.position, length)?;
            self.next_chunk_bytes = (self.next_chunk_bytes * 2).min(REMOTE_MAX_CHUNK_BYTES);
        }

        let available = self.available().ok_or(io::ErrorKind::UnexpectedEof)?;
        let count = available.len().min(buffer.len());

        buffer[..count].copy_from_slice(&available[..count]);
        self.position += count as u64;

        Ok(count)
    }
}

impl Seek for RemoteFile {
    fn seek(&mut self, target: SeekFrom) -> io::Result<u64> {
        let position = match target {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::End(offset) => self.size.checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
        };

        self.position = position.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start of the file"))?;

        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::{write::SimpleFileOptions, ZipWriter};

    use super::*;

    fn jar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));

        for (path, contents) in files {
            writer.start_file(*path, SimpleFileOptions::default()).expect("entry can be added");
            writer.write_all(contents).expect("entry can be written");
        }

        writer.finish().expect("archive can be finished").into_inner()
    }

    #[test]
    fn reads_fabric_rules_and_bundled_mods() {
        let library = jar(&[("fabric.mod.json", br#"{"id": "lib", "version": "2.0", "depends": {"ignored": "*"}}"#)]);
        let bytes = jar(&[
            (
                "fabric.mod.json",
                b"{\"id\": \"a\", \"version\": \"1.0\", \"description\": \"two\nlines\", \"provides\": [\"alias\"],
                   \"depends\": {\"b\": [\"1.x\", \"2.x\"]}, \"breaks\": {\"c\": \"<3\"}, \"jars\": [{\"file\": \"lib.jar\"}]}",
            ),
            ("lib.jar", &library),
        ]);

        let metadata = read_jar(Cursor::new(bytes), LoaderKind::Fabric, 0).expect("jar is valid");
        let provided: Vec<_> = metadata.provides.iter().map(|p| (p.id.as_str(), p.version.as_str(), p.bundled)).collect();
        let rules: Vec<_> = metadata.rules.iter().map(|r| (r.kind, r.target.as_str(), r.ranges.join("|"))).collect();

        assert_eq!(provided, [("a", "1.0", false), ("alias", "1.0", false), ("lib", "2.0", true)]);
        assert_eq!(rules, [(RuleKind::Requires, "b", "1.x|2.x".to_string()), (RuleKind::Breaks, "c", "<3".to_string())]);
    }

    #[test]
    fn reads_neoforge_rules() {
        let bytes = jar(&[
            ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\nImplementation-Version: 4.2\r\n"),
            (
                "META-INF/neoforge.mods.toml",
                br#"
                [[mods]]
                modId = "a"
                version = "${file.jarVersion}"
                [[dependencies.a]]
                modId = "b"
                type = "required"
                versionRange = "[1,2)"
                [[dependencies.a]]
                modId = "c"
                type = "incompatible"
                [[dependencies.a]]
                modId = "d"
                mandatory = false
                "#,
            ),
        ]);

        let metadata = read_jar(Cursor::new(bytes), LoaderKind::NeoForge, 0).expect("jar is valid");
        let kinds: Vec<_> = metadata.rules.iter().map(|r| (r.kind, r.target.as_str())).collect();

        assert_eq!(metadata.provides[0].version, "4.2");
        assert_eq!(kinds, [(RuleKind::Requires, "b"), (RuleKind::Breaks, "c"), (RuleKind::RequiresIfPresent, "d")]);
    }

    #[test]
    fn unrecognised_jars_provide_nothing() {
        let metadata = read_jar(Cursor::new(jar(&[("a.txt", b"")])), LoaderKind::Fabric, 0).expect("jar is valid");

        assert!(metadata.provides.is_empty() && metadata.rules.is_empty());
    }
}
