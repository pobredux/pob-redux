//! The native calculation engine beside PoB: on by default, with a setting that turns it off.

use pob_engine::hybrid;
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::{game, AppState};

#[derive(Serialize)]
pub struct NativeEngineStatus {
    on: bool,
    /// `POB_REDUX_ENGINE` decides, so the setting has no effect.
    forced: bool,
}

/// Safe mode starts with PoB alone, so that nothing the native engine does can keep the app from opening.
pub fn on_at_start(app: &AppHandle) -> bool {
    hybrid::forced().unwrap_or_else(|| !crate::safe_mode() && !game::load_settings(app).native_engine_off)
}

#[tauri::command]
pub fn native_engine_status(app: AppHandle) -> NativeEngineStatus {
    let forced = hybrid::forced();
    NativeEngineStatus { on: forced.unwrap_or_else(|| !game::load_settings(&app).native_engine_off), forced: forced.is_some() }
}

#[tauri::command]
pub async fn native_engine_set(app: AppHandle, state: State<'_, AppState>, on: bool) -> Result<NativeEngineStatus, String> {
    let _switch = crate::ENGINE_SWITCH.lock().await;
    let mut settings = game::load_settings(&app);
    settings.native_engine_off = !on;
    game::save_settings(&app, &settings)?;
    if hybrid::forced().is_none() {
        let (_, engine, pool, _) = state.runtime();
        tauri::async_runtime::spawn_blocking(move || {
            pool.set_native(on);
            engine.set_native(on)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        crate::request_heap_reclaim();
    }
    Ok(native_engine_status(app))
}
