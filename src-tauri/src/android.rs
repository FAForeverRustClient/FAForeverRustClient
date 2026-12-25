//! What the Android client needs from its own Kotlin in `gen/android`: the
//! engine app, through `GameAppPlugin`, whose logic is in
//! [`crate::game_app`], built on every platform; and the network while the
//! browser has the sign-in, through `SignInPlugin`. This is the Kotlin calls
//! alone.

use std::sync::Arc;

use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{Manager, Wry};

use crate::game_app::{GameAppLauncher, KotlinCalls};

/// The app's Kotlin package.
const APP_PACKAGE: &str = "com.faforever.rustclient";

/// The app's `GameAppPlugin`.
pub(crate) struct GameAppKotlin(PluginHandle<Wry>);

impl KotlinCalls for GameAppKotlin {
    fn call(
        &self,
        command: &'static str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.0
            .run_mobile_plugin::<serde_json::Value>(command, args)
            .map_err(|error| error.to_string())
    }
}

/// The engine app's launcher, kept so that Settings asks the same Kotlin the
/// launches go through.
struct GameApp(Arc<GameAppLauncher<GameAppKotlin>>);

/// The Tauri plugin that registers `GameAppPlugin` and hands the launcher to
/// `faf_app`, which from then on starts replays and offline games in the
/// engine app.
pub(crate) fn plugin() -> TauriPlugin<Wry> {
    Builder::new("android-game-app")
        .setup(|app, api| {
            let kotlin = api.register_android_plugin(APP_PACKAGE, "GameAppPlugin")?;
            let replays = app.path().app_cache_dir()?.join("game-app-replay");
            let launcher = Arc::new(GameAppLauncher::new(
                Arc::new(GameAppKotlin(kotlin)),
                replays,
            ));
            faf_app::infra::game_app::set_game_app(launcher.clone());
            app.manage(GameApp(launcher));
            Ok(())
        })
        .build()
}

/// The Tauri plugin that registers `SignInPlugin`, which keeps the client on
/// the network while a sign-in waits for the browser.
pub(crate) fn sign_in_plugin() -> TauriPlugin<Wry> {
    Builder::new("android-sign-in")
        .setup(|_app, api| {
            let kotlin = api.register_android_plugin(APP_PACKAGE, "SignInPlugin")?;
            faf_app::infra::sign_in_hold::set_hold(Arc::new(move |on| {
                let command = if on { "hold" } else { "release" };
                if let Err(error) = kotlin.run_mobile_plugin::<serde_json::Value>(command, ()) {
                    tracing::warn!(%error, command, "the sign-in's foreground service");
                }
            }));
            Ok(())
        })
        .build()
}

/// Give the client the app's own folders, asked of Android itself.
///
/// The client finds its folders as a Linux program does, under `HOME`, and
/// `MainActivity` sets that before this library starts. What the activity sets
/// does not always arrive here: an arm64 build on an x86_64 device runs
/// translated, and has an environment of its own. Without `HOME` no settings
/// were saved and no replay could be opened. The folders are the ones
/// `MainActivity` names, so nothing moves where that already worked.
pub(crate) fn use_app_folders(app: &tauri::App) -> tauri::Result<()> {
    let data = app.path().app_data_dir()?;
    std::env::set_var("HOME", data.join("files"));
    std::env::set_var("TMPDIR", app.path().app_cache_dir()?);
    // Android's `getNoBackupFilesDir`: private to the app, and left out of its
    // backups.
    faf_app::infra::secret_store::use_folder(data.join("no_backup"));
    Ok(())
}

/// The engine app's launcher, for the commands in [`crate::game_app`].
pub(crate) fn launcher(
    app: &tauri::AppHandle,
) -> Result<Arc<GameAppLauncher<GameAppKotlin>>, String> {
    app.try_state::<GameApp>()
        .map(|game_app| game_app.0.clone())
        .ok_or_else(|| "the engine app's plugin is not loaded".to_owned())
}
