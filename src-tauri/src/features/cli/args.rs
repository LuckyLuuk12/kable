// here we parse the command line arguments and run match-based whatever command the user has given us
// for now we only support running a "profile" (which refreshes auth for default account and launches the game)
use clap::Parser;

use crate::features::accounts::management::refresh_accounts;
use crate::features::customization::settings::load_settings;
use crate::features::launcher::launch::launch_game_and_wait;
use crate::features::profiles::management::get_profile;
use crate::features::profiles::minimalize::cleanup_orphaned_resources;
use crate::Logger;

#[derive(Parser, Debug)]
pub struct Args {
    #[arg(long)]
    pub launch_profile: Option<String>,
}

pub fn parse_args() -> Args {
    Args::parse()
}

/**
 * This is called in lib.rs run() before any UI is initialized, we should preload settings and required data here and
 * based on args maybe skip UI, or work as a CLI launcher.
 */
pub async fn handle_args(args: Args) -> Result<bool, String> {
    crate::system::cache::initialize(crate::system::fs::cache_dir()?).await?;

    // 1. Load app settings
    let settings = load_settings().await?;

    crate::Logger::update_log_config(&settings);
    crate::system::fs::set_game_directory(settings.general.game_directory.as_deref());

    std::thread::spawn(|| {
        if let Err(error) = Logger::cleanup_logs() {
            Logger::warn_global(&format!("[STARTUP] Failed to remove old logs: {error}"), None);
        }
    });

    // 2. Handle launch arguments. Launching refreshes the account it needs itself.
    if let Some(profile_id) = args.launch_profile {
        let profile = get_profile(&profile_id).await?;
        // Stay until the game exits: this process reads its output and records the play time.
        launch_game_and_wait(profile).await?;
        return Ok(false);
    }

    // 3. Refresh accounts in the background: this needs the network, so it must
    // neither delay startup nor stop it when the user is offline.
    tokio::spawn(async {
        if let Err(error) = refresh_accounts().await {
            Logger::warn(&format!("[STARTUP] Failed to refresh accounts: {error}"), None);
        }
    });

    // 4. Clean up before the UI can create or change profiles, whose files would look orphaned halfway.
    if let Err(error) = cleanup_orphaned_resources().await {
        Logger::warn_global(&format!("[STARTUP] Cleanup of orphaned resources failed: {error}"), None);
    }

    Ok(true)
}
