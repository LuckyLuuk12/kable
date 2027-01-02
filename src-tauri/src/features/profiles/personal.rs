//! The parts of a profile that belong to the person who plays it.
//!
//! Copies start without its statistics. Exports and imports also leave out the favorite mark and the account,
//! because they are meant to share a profile with someone else. Setting `includePersonal` to `true` in the extra
//! advanced settings keeps all of these.

use api_types::profiles::KableProfile;
use api_types::settings::CategorizedLauncherSettings;

use crate::{features::customization::settings::load_settings, Logger};

/// The extra advanced setting that keeps the personal parts.
const INCLUDE_PERSONAL_KEY: &str = "includePersonal";

/// Makes the statistics of a copy those of a new profile, unless the user chose to keep them.
pub async fn clean_copy(profile: &mut KableProfile) {
    if !should_include().await {
        reset_statistics(profile);
    }
}

/// Removes everything personal from an exported or imported profile, unless the user chose to keep it.
pub async fn clean_shared(profile: &mut KableProfile) {
    if !should_include().await {
        reset_statistics(profile);
        profile.metadata.favorite = false;
        profile.settings.launch_with_account = None;
    }
}

async fn should_include() -> bool {
    match load_settings().await {
        Ok(settings) => is_included(&settings),
        Err(error) => {
            Logger::warn_global(&format!("Leaving out what is personal, because the settings can't be read: {error}"), None);
            false
        }
    }
}

fn is_included(settings: &CategorizedLauncherSettings) -> bool {
    settings.advanced.extra.get(INCLUDE_PERSONAL_KEY).is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
}

fn reset_statistics(profile: &mut KableProfile) {
    let now = chrono::Utc::now().to_rfc3339();

    profile.metadata.created.clone_from(&now);
    profile.metadata.last_used = now;
    profile.metadata.total_time_played_ms = 0;
    profile.metadata.times_launched = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_parts_are_only_included_when_set_to_true() {
        let mut settings = CategorizedLauncherSettings::default();
        assert!(!is_included(&settings));

        for (value, expected) in [("true", true), (" True ", true), ("false", false), ("", false)] {
            settings.advanced.extra.insert(INCLUDE_PERSONAL_KEY.to_string(), value.to_string());
            assert_eq!(is_included(&settings), expected, "value {value:?}");
        }
    }
}
