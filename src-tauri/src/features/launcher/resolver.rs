use crate::{
    integrations::minecraft::{
        assets::AssetResolver,
        libraries::LibraryResolver,
        log_config::LogConfigResolver,
        natives::NativeResolver,
        rules::{rules_allow, RuleContext},
        versions::types::{Arg, Arguments, McVersionManifest, RuleArg, StringOrList},
    },
    system::{
        activity,
        download::{self, FileDownload},
    },
    Logger,
};
use api_types::profiles::{KableProfile, ProfileVersionType};
use std::{path::Path, process::Command};

fn classpath_separator() -> &'static str {
    if cfg!(windows) {
        ";"
    } else {
        ":"
    }
}

/// The `${name}` placeholders of a launch with their values, resolved once.
struct LaunchVariables(Vec<(&'static str, String)>);

impl LaunchVariables {
    async fn resolve(
        profile: &KableProfile,
        manifest: &McVersionManifest,
        classpath: &str,
        log_config_path: Option<&Path>,
        game_dir: &Path,
    ) -> Result<Self, String> {
        let mc_root = crate::system::fs::mc_dir()?;
        let path = |path: &Path| path.to_string_lossy().into_owned();

        let account =
            crate::features::accounts::management::get_active_account_for_launch(profile.settings.launch_with_account.clone()).await?;

        let (width, height) = crate::app_handle()?
            .primary_monitor()
            .ok()
            .flatten()
            .map(|monitor| {
                let work_area = monitor.work_area();

                (work_area.size.width.saturating_sub(100), work_area.size.height.saturating_sub(100))
            })
            .unwrap_or((800, 600));

        let asset_index = manifest.asset_index.as_ref().and_then(|index| index.id.clone()).unwrap_or_default();

        let version_type = profile.version.version_type.clone().unwrap_or(ProfileVersionType::Release).to_string();

        let mut variables = vec![
            ("${assets_index_name}", asset_index),
            ("${assets_root}", path(&mc_root.join(crate::constants::ASSETS_DIR))),
            // The game directory is the isolated Kable runtime, not the user's
            // original .minecraft directory.
            ("${game_directory}", path(game_dir)),
            ("${version_name}", profile.version.id.clone()),
            ("${version_type}", version_type),
            ("${launcher_name}", env!("CARGO_PKG_NAME").to_string()),
            ("${launcher_version}", env!("CARGO_PKG_VERSION").to_string()),
            ("${natives_directory}", path(&mc_root.join(crate::constants::NATIVES_DIR).join(&profile.version.id))),
            ("${library_directory}", path(&mc_root.join(crate::constants::LIBRARIES_DIR))),
            ("${classpath}", classpath.to_string()),
            ("${classpath_separator}", classpath_separator().to_string()),
            ("${resolution_width}", width.to_string()),
            ("${resolution_height}", height.to_string()),
            ("${quickPlayMultiplayer}", "false".to_string()),
            ("${quickPlaySingleplayer}", "false".to_string()),
            ("${quickPlayRealms}", "false".to_string()),
            ("${quickPlayPath}", String::new()),
            ("${path}", log_config_path.map(path).unwrap_or_default()),
        ];

        // Without an account these are replaced with nothing.
        let (token, name, uuid, xuid, user_type) = account
            .map(|account| {
                (
                    account.access_token,
                    account.minecraft_profile.name,
                    account.minecraft_profile.id,
                    account.remote_id,
                    account.account_type,
                )
            })
            .unwrap_or_default();

        variables.extend([
            ("${auth_access_token}", token),
            ("${auth_player_name}", name),
            ("${auth_xuid}", xuid),
            // clientid/clientId is not necessarily the Minecraft UUID. Keep this
            // mapping until the account model exposes the actual client ID.
            ("${clientid}", uuid.clone()),
            ("${clientId}", uuid.clone()),
            ("${auth_uuid}", uuid),
            ("${user_type}", user_type),
        ]);

        Ok(Self(variables))
    }

    fn replace(&self, value: &str) -> String {
        self.0.iter().fold(value.to_string(), |result, (name, value)| result.replace(name, value))
    }
}

fn resolve_arguments(args: &[Arg], context: &RuleContext, variables: &LaunchVariables) -> Vec<String> {
    let mut resolved = Vec::new();

    for arg in args {
        match arg {
            Arg::String(value) => resolved.push(variables.replace(value)),

            Arg::Rule(RuleArg { rules, value }) if rules_allow(rules.as_deref(), context) => match value {
                Some(StringOrList::Single(value)) => resolved.push(variables.replace(value)),
                Some(StringOrList::List(values)) => resolved.extend(values.iter().map(|value| variables.replace(value))),
                None => {}
            },

            Arg::Rule(_) => {}
        }
    }

    resolved
}

fn resolve_jvm_arguments(manifest: &McVersionManifest, context: &RuleContext, variables: &LaunchVariables) -> Vec<String> {
    match &manifest.arguments {
        Some(Arguments::Structured(arguments)) => [&arguments.jvm, &arguments.default_user_jvm]
            .into_iter()
            .flatten()
            .flat_map(|args| resolve_arguments(args, context, variables))
            .collect(),
        Some(Arguments::Mixed(arguments)) => resolve_arguments(arguments, context, variables),
        Some(Arguments::Flat(arguments)) => arguments.iter().map(|argument| variables.replace(argument)).collect(),
        None => Vec::new(),
    }
}

fn resolve_game_arguments(manifest: &McVersionManifest, context: &RuleContext, variables: &LaunchVariables) -> Vec<String> {
    match &manifest.arguments {
        Some(Arguments::Structured(arguments)) => {
            arguments.game.as_ref().map(|args| resolve_arguments(args, context, variables)).unwrap_or_default()
        }
        Some(Arguments::Mixed(arguments)) => resolve_arguments(arguments, context, variables),
        Some(Arguments::Flat(arguments)) => arguments.iter().map(|argument| variables.replace(argument)).collect(),
        None => Vec::new(),
    }
}

/// The client JAR of a version.
///
/// An existing one is always kept: loaders and users may have changed it.
fn client_jar_download(manifest: &McVersionManifest) -> Result<FileDownload, String> {
    let path = crate::system::fs::mc_dir()?
        .join(crate::constants::VERSIONS_DIR)
        .join(&manifest.id)
        .join(format!("{}.jar", manifest.id));

    if path.is_file() {
        return Ok(FileDownload { path, keep_existing: true, ..Default::default() });
    }

    let Some(download) = manifest.downloads.as_ref().and_then(|downloads| downloads.client.as_ref()) else {
        return Err(format!("Minecraft version {} has no client download information", manifest.id));
    };

    let Some(url) = &download.url else {
        return Err(format!("Minecraft version {} has no client download URL", manifest.id));
    };

    Ok(FileDownload { keep_existing: true, ..download.file_download(url.clone(), path) })
}

fn add_client_jar_to_classpath(library_classpath: String, client_jar: &Path) -> String {
    if library_classpath.is_empty() {
        return client_jar.to_string_lossy().to_string();
    }

    format!("{}{}{}", library_classpath, classpath_separator(), client_jar.to_string_lossy())
}

async fn build_command(manifest: &McVersionManifest, profile: &KableProfile, game_dir: &Path) -> Result<Command, String> {
    let asset_resolver = AssetResolver::new()?;
    let library_resolver = LibraryResolver::new()?;
    let native_resolver = NativeResolver::new()?;
    let log_config_resolver = LogConfigResolver::new()?;

    let libraries = manifest.libraries.as_deref().unwrap_or(&[]);

    Logger::debug_global(
        format!("Resolving Minecraft {} with {} libraries", manifest.id, libraries.len()).as_str(),
        Some(profile.id.as_str()),
    );

    // Collect everything first, so the downloads run together and their progress
    // covers the whole launch.
    let natives = native_resolver.downloads(libraries)?;
    let log_config = log_config_resolver.download(manifest)?;
    let client = client_jar_download(manifest)?;
    let client_jar = client.path.clone();

    let mut files = asset_resolver.downloads(manifest).await?;
    files.extend(library_resolver.downloads(libraries)?);
    files.extend(natives.iter().cloned());
    files.extend(log_config.iter().cloned());
    files.push(client);

    download::ensure_files(files).await?;

    activity::phase("Starting Minecraft");

    let natives_dir = native_resolver.extract(&natives, &profile.version.id).await?;

    let log_config_path = match &log_config {
        Some(file) => Some(log_config_resolver.generate(&file.path).await?),
        None => None,
    };

    let library_classpath = library_resolver.resolve_classpath(libraries)?;

    let classpath = add_client_jar_to_classpath(library_classpath, &client_jar);

    let configured_java = crate::features::customization::settings::load_settings().await?.general.java_path;
    let required_java = manifest.java_version.as_ref().and_then(|java| u32::try_from(java.major_version).ok());

    let java_path =
        tokio::task::spawn_blocking(move || crate::system::java::find_java_executable(configured_java.as_deref(), required_java))
            .await
            .map_err(|error| format!("Looking for Java was interrupted: {error}"))??;

    let context = RuleContext::current();

    let variables = LaunchVariables::resolve(profile, manifest, &classpath, log_config_path.as_deref(), game_dir).await?;

    let mut jvm_args = resolve_jvm_arguments(manifest, context, &variables);

    let game_args = resolve_game_arguments(manifest, context, &variables);

    /*
     * The classpath is normally supplied by the manifest.
     * Keep this fallback for old manifests.
     */
    if !jvm_args.iter().any(|arg| arg == "-cp" || arg == "-classpath") {
        jvm_args.push("-cp".to_string());
        jvm_args.push(classpath.clone());
    }

    /*
     * Logging configuration is separate from the regular
     * JVM argument list in the version manifest.
     *
     * ${path} is replaced with the actual downloaded XML
     * configuration file under assets/log_configs.
     */
    if let Some(logging) = &manifest.logging {
        if let Some(client) = &logging.client {
            if let Some(argument) = &client.argument {
                jvm_args.push(variables.replace(argument));
            }
        }
    }

    /*
     * User-defined JVM arguments from the profile (e.g. -Xmx12288M) come last,
     * so they override anything above: for repeated flags the JVM uses the last
     * occurrence. This deliberately includes -cp or -Djava.library.path; the
     * profile's arguments always win.
     */
    jvm_args.extend(profile.settings.java_args.iter().map(|arg| arg.trim()).filter(|arg| !arg.is_empty()).map(str::to_string));

    let main_class = manifest.main_class.as_deref().ok_or_else(|| format!("Minecraft manifest {} has no main class", manifest.id))?;

    let mut cmd = Command::new(&java_path);

    cmd.args(&jvm_args);
    cmd.arg(main_class);
    cmd.args(&game_args);

    Logger::debug_global(format!("Java executable: {}", java_path).as_str(), Some(profile.id.as_str()));

    Logger::debug_global(format!("Game directory: {}", game_dir.display()).as_str(), Some(profile.id.as_str()));

    Logger::debug_global(format!("Natives directory: {}", natives_dir.display()).as_str(), Some(profile.id.as_str()));

    if let Some(log_config_path) = &log_config_path {
        Logger::debug_global(format!("Log configuration: {}", log_config_path.display()).as_str(), Some(profile.id.as_str()));
    }

    Logger::debug_global(
        format!("Classpath entries: {}", classpath.split(classpath_separator()).count()).as_str(),
        Some(profile.id.as_str()),
    );

    Logger::debug_global(format!("Main class: {}", main_class).as_str(), Some(profile.id.as_str()));

    Logger::debug_global(format!("JVM arguments: {:?}", jvm_args).as_str(), Some(profile.id.as_str()));

    Ok(cmd)
}

pub async fn resolve(profile: KableProfile, game_dir: &Path) -> Result<Command, String> {
    let manifest_path = crate::system::fs::mc_dir()?
        .join(crate::constants::VERSIONS_DIR)
        .join(&profile.version.id)
        .join(format!("{}.json", profile.version.id));

    let raw = crate::system::fs::read_str(manifest_path).await?;

    let manifest = crate::integrations::minecraft::versions::load_version_manifest(raw)?;

    let resolved = crate::integrations::minecraft::manifest::resolve_manifest_chain(manifest).await?;

    Logger::debug_global(format!("Resolved Minecraft manifest chain for profile: {:?}", profile).as_str(), None);

    build_command(&resolved, &profile, game_dir).await
}
