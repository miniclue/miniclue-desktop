//! Commands for local AI model management.

use tauri::{AppHandle, State};

use crate::error::ApiError;
use crate::hardware::detect_hardware;
use crate::services::llama_server::LlamaStatus;
use crate::services::model_manager::{
    recommend_model_id, LocalModelStatus, ModelCatalog, ModelEntry,
};
use crate::state::AppState;

async fn resolve_local_chat_launch_paths(
    state: &AppState,
    app_handle: &AppHandle,
    model_id: &str,
) -> Result<(String, Option<String>), ApiError> {
    let status = state
        .model_manager
        .get_model_status(model_id, app_handle)
        .map_err(ApiError::internal_error)?;

    if !status.is_downloaded {
        return Err(ApiError::invalid_input(format!(
            "Model '{}' is not downloaded",
            model_id
        )));
    }

    let model_path = status.path.ok_or_else(|| {
        ApiError::invalid_input(format!(
            "Model '{}' GGUF file not found in app data models directory",
            model_id
        ))
    })?;

    if status.mmproj_path.is_none() {
        let catalog = state
            .model_manager
            .get_catalog(app_handle)
            .await
            .map_err(ApiError::internal_error)?;
        let is_vision = catalog
            .models
            .iter()
            .find(|m| m.id == model_id)
            .map(|m| m.vision)
            .unwrap_or(false);
        if is_vision {
            return Err(ApiError::invalid_input(format!(
                "Vision model '{}' requires mmproj file, but it was not found",
                model_id
            )));
        }
    }

    Ok((model_path, status.mmproj_path))
}

// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

/// Return the model catalog (cached remote → bundled fallback).
#[tauri::command]
#[specta::specta]
pub async fn get_model_catalog(
    state: State<'_, AppState>,
    app_handle: AppHandle,
) -> Result<ModelCatalog, ApiError> {
    state
        .model_manager
        .get_catalog(&app_handle)
        .await
        .map_err(ApiError::internal_error)
}

/// Return the recommended model ID for this machine based on hardware.
#[tauri::command]
#[specta::specta]
pub async fn get_recommended_model_id(state: State<'_, AppState>) -> Result<String, ApiError> {
    let profile = detect_hardware(&state.app_data_dir).await;
    let has_gpu = !matches!(
        profile.gpu_class,
        crate::hardware::GpuClass::CpuOnly | crate::hardware::GpuClass::Unknown
    );
    let id = recommend_model_id(profile.total_ram_bytes, has_gpu);
    Ok(id.to_string())
}

// ---------------------------------------------------------------------------
// Model status
// ---------------------------------------------------------------------------

/// Return download/presence status for a specific model ID.
#[tauri::command]
#[specta::specta]
pub async fn get_local_model_status(
    state: State<'_, AppState>,
    app_handle: AppHandle,
    model_id: String,
) -> Result<LocalModelStatus, ApiError> {
    state
        .model_manager
        .get_model_status(&model_id, &app_handle)
        .map_err(ApiError::internal_error)
}

/// Return the absolute path to the shared local-model storage directory.
#[tauri::command]
#[specta::specta]
pub async fn get_models_storage_path(
    state: State<'_, AppState>,
    app_handle: AppHandle,
) -> Result<String, ApiError> {
    state
        .model_manager
        .get_models_storage_dir(&app_handle)
        .map_err(ApiError::internal_error)
}

// ---------------------------------------------------------------------------
// Download / Delete
// ---------------------------------------------------------------------------

/// Start downloading a model in the background with progress events.
///
/// Emits `"model-download-progress"` events during download.
/// Returns the local file path when complete.
#[tauri::command]
#[specta::specta]
pub async fn download_local_model(
    state: State<'_, AppState>,
    app_handle: AppHandle,
    model_id: String,
) -> Result<String, ApiError> {
    // Look up entry from catalog
    let catalog = state
        .model_manager
        .get_catalog(&app_handle)
        .await
        .map_err(ApiError::internal_error)?;

    let entry: &ModelEntry = catalog
        .models
        .iter()
        .find(|m| m.id == model_id)
        .ok_or_else(|| ApiError::not_found(format!("Model '{}' not in catalog", model_id)))?;

    let path = state
        .model_manager
        .download_model(
            &model_id,
            &entry.hf_repo,
            &entry.hf_filename,
            entry.mmproj_filename.as_deref(),
            &app_handle,
        )
        .await
        .map_err(ApiError::internal_error)?;

    Ok(path)
}

/// Delete a downloaded model from disk.
#[tauri::command]
#[specta::specta]
pub async fn delete_local_model(
    state: State<'_, AppState>,
    app_handle: AppHandle,
    model_id: String,
) -> Result<(), ApiError> {
    state
        .model_manager
        .delete_model(&model_id, &app_handle)
        .map_err(ApiError::internal_error)?;

    // Remove this model from the enabled-models set, and clear the active-server fields
    // if they pointed at the deleted model.
    let mut config = state.config.write().await;
    config
        .settings
        .local_chat_enabled_models
        .retain(|id| id != &model_id);
    if config.settings.local_chat_model_id.as_deref() == Some(&model_id) {
        config.settings.local_chat_model_id = None;
        config.settings.local_chat_model_path = None;
        config.settings.local_chat_mmproj_path = None;
        config.settings.local_chat_enabled = false;
        config
            .save()
            .map_err(|e| ApiError::internal_error(e.to_string()))?;
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Enable / Disable
// ---------------------------------------------------------------------------

/// Enable or disable a specific local model in the chat model selector.
///
/// When `enabled = true` the model is added to `local_chat_enabled_models` so it
/// appears in the model selector dropdown.
///
/// When `enabled = false` the model is removed from the enabled set.  If it was
/// the currently loaded server model, the server is NOT stopped — the user can
/// still finish an in-flight conversation; the model will simply no longer appear
/// in the selector after the next page refresh.
#[tauri::command]
#[specta::specta]
pub async fn set_local_chat_enabled(
    state: State<'_, AppState>,
    app_handle: AppHandle,
    enabled: bool,
    model_id: Option<String>,
) -> Result<(), ApiError> {
    log::debug!(
        "[set_local_chat_enabled] called: enabled={}, model_id={:?}",
        enabled,
        model_id
    );

    let mut config = state.config.write().await;

    if let Some(ref mid) = model_id {
        // Validate the model is actually downloaded before enabling it
        if enabled {
            let (model_path, mmproj_path) =
                resolve_local_chat_launch_paths(&state, &app_handle, mid).await?;

            // Add to enabled set (deduplicated)
            if !config.settings.local_chat_enabled_models.contains(mid) {
                config.settings.local_chat_enabled_models.push(mid.clone());
            }

            // Update the active-server fields so the server starts with this model
            config.settings.local_chat_enabled = true;
            config.settings.local_chat_model_id = Some(mid.clone());
            config.settings.local_chat_model_path = Some(model_path);
            config.settings.local_chat_mmproj_path = mmproj_path;
        } else {
            // Remove from enabled set
            config
                .settings
                .local_chat_enabled_models
                .retain(|id| id != mid);

            // If the removed model was the loaded server model, mark it disabled
            if config.settings.local_chat_model_id.as_deref() == Some(mid) {
                config.settings.local_chat_enabled = false;
            }
        }
    } else {
        return Err(ApiError::invalid_input(
            "model_id is required when toggling local chat",
        ));
    }

    log::debug!(
        "[set_local_chat_enabled] saving config: local_chat_enabled={}, local_chat_model_id={:?}, enabled_models={:?}",
        config.settings.local_chat_enabled,
        config.settings.local_chat_model_id,
        config.settings.local_chat_enabled_models,
    );

    config
        .save()
        .map_err(|e| ApiError::internal_error(e.to_string()))?;

    log::info!(
        "[set_local_chat_enabled] config saved. enabled={}, model_id={:?}",
        config.settings.local_chat_enabled,
        config.settings.local_chat_model_id
    );

    Ok(())
}

/// Pre-warm the chat llama-server for a local model selected in the chat UI.
#[tauri::command]
#[specta::specta]
pub async fn prewarm_local_chat_model(
    state: State<'_, AppState>,
    app_handle: AppHandle,
    model_id: String,
) -> Result<(), ApiError> {
    {
        let config = state.config.read().await;
        if !config
            .settings
            .local_chat_enabled_models
            .contains(&model_id)
        {
            return Err(ApiError::invalid_input(format!(
                "Model '{}' is not enabled for local chat",
                model_id
            )));
        }
    }

    let (model_path, mmproj_path) =
        resolve_local_chat_launch_paths(&state, &app_handle, &model_id).await?;

    {
        let mut config = state.config.write().await;
        config.settings.local_chat_enabled = true;
        config.settings.local_chat_model_id = Some(model_id);
        config.settings.local_chat_model_path = Some(model_path.clone());
        config.settings.local_chat_mmproj_path = mmproj_path.clone();
        config
            .save()
            .map_err(|e| ApiError::internal_error(e.to_string()))?;
    }

    state
        .llama_server
        .start_chat_server_background(app_handle, model_path, mmproj_path);

    Ok(())
}

// ---------------------------------------------------------------------------
// Server status
// ---------------------------------------------------------------------------

/// Return the current status of both llama-server instances.
#[tauri::command]
#[specta::specta]
pub async fn get_llama_server_status(state: State<'_, AppState>) -> Result<LlamaStatus, ApiError> {
    Ok(state.llama_server.status_summary().await)
}
