use crate::catalog;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomProvider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub configured_providers: HashSet<String>,
    #[serde(default)]
    pub provider_api_keys_fallback: HashMap<String, String>,
    #[serde(default)]
    pub custom_provider_api_keys_fallback: HashMap<String, String>,
    #[serde(default)]
    pub model_preferences: HashMap<String, HashMap<String, bool>>,
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub custom_providers: Vec<CustomProvider>,
    #[serde(skip)]
    pub config_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppSettings {
    /// Whether the local chat model is enabled (downloaded and configured).
    #[serde(default)]
    pub local_chat_enabled: bool,
    /// Absolute path to the local chat model GGUF file, if set.
    /// Still used by the llama-server startup logic to know which file to load.
    #[serde(default)]
    pub local_chat_model_path: Option<String>,
    /// Absolute path to the mmproj GGUF file for vision models, if applicable.
    #[serde(default)]
    pub local_chat_mmproj_path: Option<String>,
    /// ID of the model the llama-server was last started with (e.g. "qwen3-4b-q4").
    #[serde(default)]
    pub local_chat_model_id: Option<String>,
    /// Set of model IDs that the user has enabled for the chat model selector.
    /// Each downloaded model can be independently added/removed here.
    #[serde(default)]
    pub local_chat_enabled_models: Vec<String>,
}

impl AppConfig {
    pub fn load(app_data_dir: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let config_path = app_data_dir.join("config.json");

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)?;
            let mut config: AppConfig = serde_json::from_str(&content)?;
            config.config_path = config_path;
            if config.migrate_stale_model_preferences() {
                config.save()?;
            }
            Ok(config)
        } else {
            let config = AppConfig {
                configured_providers: HashSet::new(),
                provider_api_keys_fallback: HashMap::new(),
                custom_provider_api_keys_fallback: HashMap::new(),
                model_preferences: HashMap::new(),
                settings: AppSettings::default(),
                custom_providers: Vec::new(),
                config_path: config_path.clone(),
            };
            config.save()?;
            Ok(config)
        }
    }

    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(&self.config_path, content)?;
        Ok(())
    }

    /// Creates a backup copy of the current configuration for rollback purposes
    pub fn backup(&self) -> Self {
        self.clone()
    }

    /// Restores configuration from a backup
    pub fn restore(&mut self, backup: &AppConfig) {
        self.configured_providers = backup.configured_providers.clone();
        self.provider_api_keys_fallback = backup.provider_api_keys_fallback.clone();
        self.custom_provider_api_keys_fallback = backup.custom_provider_api_keys_fallback.clone();
        self.model_preferences = backup.model_preferences.clone();
        self.settings = backup.settings.clone();
        self.custom_providers = backup.custom_providers.clone();
    }

    pub fn has_provider_key(&self, provider: &str) -> bool {
        self.configured_providers.contains(provider)
    }

    pub fn mark_provider_key_configured(&mut self, provider: &str) {
        self.configured_providers.insert(provider.to_string());
    }

    pub fn clear_provider_key_configured(&mut self, provider: &str) {
        self.configured_providers.remove(provider);
        self.provider_api_keys_fallback.remove(provider);
    }

    pub fn set_provider_api_key_fallback(&mut self, provider: &str, api_key: String) {
        self.provider_api_keys_fallback
            .insert(provider.to_string(), api_key);
    }

    pub fn get_provider_api_key_fallback(&self, provider: &str) -> Option<&str> {
        self.provider_api_keys_fallback
            .get(provider)
            .map(std::string::String::as_str)
    }

    pub fn set_custom_provider_api_key_fallback(&mut self, provider_id: &str, api_key: String) {
        self.custom_provider_api_keys_fallback
            .insert(provider_id.to_string(), api_key);
    }

    pub fn get_custom_provider_api_key_fallback(&self, provider_id: &str) -> Option<&str> {
        self.custom_provider_api_keys_fallback
            .get(provider_id)
            .map(std::string::String::as_str)
    }

    pub fn clear_custom_provider_api_key_fallback(&mut self, provider_id: &str) {
        self.custom_provider_api_keys_fallback.remove(provider_id);
    }

    pub fn get_model_preference(&self, provider: &str, model: &str) -> bool {
        self.model_preferences
            .get(provider)
            .and_then(|models| models.get(model).copied())
            .unwrap_or(false)
    }

    pub fn set_model_preference(&mut self, provider: &str, model: &str, enabled: bool) {
        self.model_preferences
            .entry(provider.to_string())
            .or_default()
            .insert(model.to_string(), enabled);
    }

    pub fn init_default_models(&mut self, provider: &str, models: &[&str]) {
        let provider_prefs = self
            .model_preferences
            .entry(provider.to_string())
            .or_default();

        for &model in models {
            provider_prefs.insert(model.to_string(), true);
        }
    }

    /// Re-initializes default models for configured providers whose stored
    /// preferences reference none of the current catalog's model IDs at all
    /// (e.g. after a catalog update renames/replaces model IDs). Without this,
    /// a provider with an entirely stale preference set would show every model
    /// as disabled.
    ///
    /// This only fires when there's zero overlap between the stored keys and
    /// the current catalog IDs, so a provider where the user has deliberately
    /// disabled every current-catalog model (stored as explicit `false`
    /// entries) is left untouched rather than having its models re-enabled.
    fn migrate_stale_model_preferences(&mut self) -> bool {
        let mut migrated = false;

        for provider in self.configured_providers.clone() {
            let current_ids = catalog::cloud_models_for_provider(&provider);
            if current_ids.is_empty() {
                continue;
            }

            let stored_prefs = self.model_preferences.get(&provider);
            let has_current_id_reference = stored_prefs.is_some_and(|prefs| {
                current_ids.iter().any(|m| prefs.contains_key(&m.id))
            });
            if has_current_id_reference {
                continue;
            }

            let default_models = catalog::cloud_default_models_for_provider(&provider);
            if !default_models.is_empty() {
                let refs: Vec<&str> = default_models.iter().map(String::as_str).collect();
                self.init_default_models(&provider, &refs);
                migrated = true;
            }
        }

        migrated
    }

    /// Get a custom provider by id
    pub fn get_custom_provider(&self, id: &str) -> Option<&CustomProvider> {
        self.custom_providers.iter().find(|p| p.id == id)
    }

    /// Add or replace a custom provider (upsert by id)
    pub fn add_custom_provider(&mut self, provider: CustomProvider) {
        if let Some(existing) = self
            .custom_providers
            .iter_mut()
            .find(|p| p.id == provider.id)
        {
            *existing = provider;
        } else {
            self.custom_providers.push(provider);
        }
    }

    /// Remove a custom provider by id, returns true if removed
    pub fn remove_custom_provider(&mut self, id: &str) -> bool {
        let len_before = self.custom_providers.len();
        self.custom_providers.retain(|p| p.id != id);
        self.custom_providers.len() < len_before
    }
}
