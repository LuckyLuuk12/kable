use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fmt, str::FromStr};

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
pub struct AccountCape {
    pub id: String,
    pub state: String,
    pub url: Option<String>,
    pub alias: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
pub struct PlayerProfile {
    pub id: String,
    pub name: String,
    pub skins: Vec<AccountSkin>,
    pub capes: Vec<AccountCape>,
}

#[derive(Default, Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, specta::Type)]
pub enum SkinModel {
    #[default]
    Classic,
    Slim,
}

impl SkinModel {
    pub fn to_api_string(&self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Slim => "slim",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseSkinModelError(String);

impl fmt::Display for ParseSkinModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown skin model '{}'", self.0)
    }
}

impl std::error::Error for ParseSkinModelError {}

impl FromStr for SkinModel {
    type Err = ParseSkinModelError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "classic" | "steve" => Ok(Self::Classic),
            "slim" | "alex" => Ok(Self::Slim),
            _ => Err(ParseSkinModelError(value.to_string())),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct SkinUploadConfig {
    pub model: SkinModel,
    pub file_path: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
pub struct SkinUploadResponse {
    pub success: bool,
    pub message: String,
    pub model_used: SkinModel,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
pub struct CurrentSkin {
    pub model: SkinModel,
    pub url: Option<String>,
    pub has_skin: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
pub struct AccountSkin {
    pub id: String,
    pub name: String,
    pub url: Option<String>,
    pub model: SkinModel,
    pub is_current: bool,
    pub uploaded_date: Option<i32>,
}

/// Structure used by the existing launcher_custom_skins.json format.
#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct CustomSkinsRoot {
    #[serde(default, rename = "customSkins")]
    pub custom_skins: HashMap<String, CustomSkinEntry>,
    pub version: Option<u32>,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct CustomSkinEntry {
    #[serde(default, rename = "capeId")]
    pub cape_id: String,
    #[serde(default, rename = "created")]
    pub created: String,
    #[serde(default, rename = "id")]
    pub id: String,
    #[serde(default, rename = "modelImage")]
    pub model_image: String,
    #[serde(default, rename = "name")]
    pub name: String,
    #[serde(default, rename = "skinImage")]
    pub skin_image: String,
    #[serde(default, rename = "slim")]
    pub slim: bool,
    #[serde(default, rename = "textureId")]
    pub texture_id: String,
    #[serde(default, rename = "updated")]
    pub updated: String,
}
