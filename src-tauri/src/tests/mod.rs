//! Helpers for tests, and tests that need more than one module.
//!
//! Tests never touch the real `.minecraft`: see `default_mc_dir` in `system/fs.rs`.

pub mod minecraft;
#[allow(dead_code, reason = "a complete environment, of which tests use what they need")]
pub mod runtime_generator;
#[allow(dead_code, reason = "a complete environment, of which tests use what they need")]
pub mod server;

use api_types::profiles::{KableProfile, KableProfileMetadata, KableProfileSettings, LoaderKind, ProfileVersion, Projects};

/// A vanilla profile without projects.
pub fn test_profile(id: &str) -> KableProfile {
    KableProfile {
        id: id.to_string(),
        metadata: KableProfileMetadata {
            name: id.to_string(),
            icon: None,
            description: None,
            created: String::new(),
            last_used: String::new(),
            favorite: false,
            total_time_played_ms: 0,
            times_launched: 0,
        },
        version: ProfileVersion {
            id: "1.21.1".to_string(),
            display_name: "1.21.1".to_string(),
            loader: LoaderKind::Vanilla,
            minecraft_version: Some("1.21.1".to_string()),
            loader_version: None,
            version_type: None,
            stable: Some(true),
            release_time: None,
            updated_time: None,
            url: None,
            sha1: None,
            compliance_level: None,
            recommended: None,
        },
        settings: KableProfileSettings {
            launch_with_account: None,
            java_args: Vec::new(),
            parameters_map: std::collections::HashMap::new(),
            enable_pack_merging: false,
            pack_order: Vec::new(),
            merged_packs: Vec::new(),
            mods: Projects::default(),
            resourcepacks: Projects::default(),
            shaders: Projects::default(),
        },
    }
}
