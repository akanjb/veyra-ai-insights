//! Veyra desktop shell and composition root.
//!
//! Wires infrastructure into the application layer and exposes the command catalogue
//! over Tauri IPC. Contains no business logic.

mod commands;
mod data;
mod files;
mod first_open;
mod instance;
mod logging;

use tauri::{Context, Manager, PackageInfo, RunEvent, Runtime};
use veyra_app::dto::BuildProfile;
use veyra_app::{Api, AppMetadata};

/// Registers Veyra's application state and command handlers on a Tauri builder.
///
/// Generic over the runtime so tests can use Tauri's mock runtime. Data services are
/// started by [`run`], so tests never touch the user's database.
pub fn configure<R: Runtime>(
    builder: tauri::Builder<R>,
    context: &Context<R>,
) -> tauri::Builder<R> {
    builder
        .manage(Api::new(app_metadata(context.package_info())))
        // Only its Rust API is used (the save dialog of `files`); the window is granted
        // none of its commands.
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(commands::handler())
}

/// Builds and runs the desktop application until it exits.
///
/// # Errors
/// Returns an error if the Tauri runtime fails to start.
pub fn run() -> Result<(), tauri::Error> {
    let context = tauri::generate_context!();
    configure(tauri::Builder::default(), &context)
        .setup(|app| {
            app.state::<Api>()
                .set_first_open(first_open::claim(app.handle()));
            data::start(app.handle());
            Ok(())
        })
        .build(context)?
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<Api>().shut_down();
            }
        });
    Ok(())
}

fn app_metadata(info: &PackageInfo) -> AppMetadata {
    AppMetadata {
        product_name: info.name.clone(),
        version: info.version.to_string(),
        build_profile: if cfg!(debug_assertions) {
            BuildProfile::Debug
        } else {
            BuildProfile::Release
        },
    }
}
