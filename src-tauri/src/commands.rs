//! Tauri command handlers, generated from the application's command catalogue.
//!
//! Each handler only forwards to the `Api` method of the same name.

use tauri::ipc::Invoke;
use tauri::{AppHandle, Manager, Runtime, async_runtime};
use veyra_app::{Api, ApiError};

/// Runs a use case on a thread that may block: many read the database, and some wait for a
/// native dialog. A panic there is answered as an internal error, so the dashboard never
/// waits for a reply that will not come.
async fn answer<T: Send + 'static>(
    use_case: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    async_runtime::spawn_blocking(use_case)
        .await
        .unwrap_or_else(|_| Err(ApiError::internal(&"a command panicked")))
}

macro_rules! tauri_commands {
    ($($name:ident($request:ty) -> $response:ty;)*) => {
        $(
            #[tauri::command]
            async fn $name<R: Runtime>(
                app: AppHandle<R>,
                request: $request,
            ) -> Result<$response, ApiError> {
                answer(move || app.state::<Api>().$name(request)).await
            }
        )*

        pub(crate) fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($name),*]
        }
    };
}

veyra_app::for_each_command!(tauri_commands);

#[cfg(test)]
mod tests {
    use tauri::async_runtime::block_on;
    use veyra_app::ApiError;

    use super::answer;

    // Builds no window: on Windows only integration tests get the manifest that needs.
    #[test]
    fn a_panic_is_answered_as_an_internal_error() {
        let answered = block_on(answer(|| -> Result<(), ApiError> {
            panic!("broken use case")
        }));
        assert!(matches!(answered, Err(ApiError::Internal { .. })));
    }
}
