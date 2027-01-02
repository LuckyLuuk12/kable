//! What is kept of removed profiles, so that someone's total statistics don't shrink with them.

use api_types::profiles::{KableProfile, RemovedProfileStatistics};

use crate::{
    constants::REMOVED_PROFILE_STATISTICS_FILE,
    system::fs::{launcher_dir, read_str, with_file_lock, write_str},
};

/// The statistics of every removed profile that was played.
///
/// # Errors
///
/// Fails if the file exists but can't be read, so that it is never mistaken for an empty one and overwritten.
pub async fn removed_profiles() -> Result<Vec<RemovedProfileStatistics>, String> {
    let path = launcher_dir()?.join(REMOVED_PROFILE_STATISTICS_FILE);

    if !path.exists() {
        return Ok(Vec::new());
    }

    serde_json::from_str(&read_str(&path).await?).map_err(|error| format!("Failed to parse {}: {error}", path.display()))
}

/// Keeps the statistics of a removed profile, and adds them to what was already kept of it.
pub async fn keep(profile: &KableProfile) -> Result<(), String> {
    let metadata = &profile.metadata;

    if metadata.total_time_played_ms == 0 && metadata.times_launched == 0 {
        return Ok(());
    }

    with_file_lock(REMOVED_PROFILE_STATISTICS_FILE, || async {
        let mut removed = removed_profiles().await?;

        if let Some(kept) = removed.iter_mut().find(|kept| kept.id == profile.id) {
            kept.total_time_played_ms = kept.total_time_played_ms.saturating_add(metadata.total_time_played_ms);
            kept.times_launched = kept.times_launched.saturating_add(metadata.times_launched);

            if metadata.last_used > kept.last_used {
                kept.last_used.clone_from(&metadata.last_used);
            }
        } else {
            removed.push(RemovedProfileStatistics {
                id: profile.id.clone(),
                name: metadata.name.clone(),
                loader: profile.version.loader,
                last_used: metadata.last_used.clone(),
                total_time_played_ms: metadata.total_time_played_ms,
                times_launched: metadata.times_launched,
            });
        }

        let content = serde_json::to_string_pretty(&removed).map_err(|error| format!("Failed to serialize statistics: {error}"))?;
        write_str(launcher_dir()?.join(REMOVED_PROFILE_STATISTICS_FILE), &content, false).await?;

        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{features::profiles::management, tests::test_profile};

    async fn kept(id: &str) -> Option<(u64, u32)> {
        let removed = removed_profiles().await.expect("the statistics can be read");
        removed.into_iter().find(|kept| kept.id == id).map(|kept| (kept.total_time_played_ms, kept.times_launched))
    }

    #[tokio::test]
    async fn statistics_outlive_their_profile() {
        let mut played = test_profile("statistics-played");
        played.metadata.total_time_played_ms = 1000;
        played.metadata.times_launched = 2;

        management::save_profile(played.clone()).await.expect("the profile can be saved");
        management::save_profile(test_profile("statistics-unplayed")).await.expect("the profile can be saved");
        assert_eq!(kept("statistics-played").await, None);

        management::delete_profile("statistics-played").await.expect("the profile exists");
        management::delete_profile("statistics-unplayed").await.expect("the profile exists");
        assert_eq!(kept("statistics-played").await, Some((1000, 2)));
        assert_eq!(kept("statistics-unplayed").await, None);

        // The game was still running when its profile was removed.
        management::add_play_time(played, 500).await.expect("the time is kept");
        assert_eq!(kept("statistics-played").await, Some((1500, 2)));
    }
}
