//! Saves reports where the user chooses and opens the data exports the user picks,
//! through the operating system's dialogs (ADR-032, ADR-040). The dashboard never names
//! a path: only the dialog's choice is written to or read.

use std::path::Path;
use std::{fs, io};

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use veyra_app::{FilePicker, FileSaver, Question};
use veyra_domain::import::ReadSeek;

/// The label of the dashboard window, which the dialog belongs to.
const MAIN_WINDOW: &str = "main";

/// A [`FileSaver`] and [`FilePicker`] backed by the native dialogs.
pub struct Dialogs<R: Runtime> {
    pub app: AppHandle<R>,
}

/// Asks a question with a button that agrees and "Cancel". Closing the dialog declines.
pub fn confirm<R: Runtime>(app: &AppHandle<R>, question: &Question) -> bool {
    let mut dialog = app
        .dialog()
        .message(&question.message)
        .title(question.title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            question.agree.to_owned(),
            "Cancel".to_owned(),
        ));
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        dialog = dialog.parent(&window);
    }
    // Runs on a command thread, never the UI thread (see `commands.rs`).
    dialog.blocking_show()
}

/// Writes a file under another name in the same folder and then renames it, so a full disk
/// or a crash leaves the file that was there before instead of half a report.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".partial");
    let partial = path.with_file_name(name);
    let written = fs::write(&partial, bytes).and_then(|()| fs::rename(&partial, path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

impl<R: Runtime> FileSaver for Dialogs<R> {
    fn save(&self, suggested_name: &str, extension: &str, bytes: &[u8]) -> Result<bool, String> {
        let mut dialog = self
            .app
            .dialog()
            .file()
            .set_file_name(suggested_name)
            .add_filter(extension.to_uppercase(), &[extension]);
        if let Some(window) = self.app.get_webview_window(MAIN_WINDOW) {
            dialog = dialog.set_parent(&window);
        }
        // Runs on a command thread, never the UI thread (see `commands.rs`).
        let Some(chosen) = dialog.blocking_save_file() else {
            return Ok(false);
        };
        let path = chosen
            .into_path()
            .map_err(|e| format!("the chosen location is not a file path: {e}"))?;
        // The error leaves out the path, which can name the user.
        write_whole(&path, bytes).map_err(|e| format!("cannot write the report: {e}"))?;
        Ok(true)
    }
}

impl<R: Runtime> FilePicker for Dialogs<R> {
    fn pick(
        &self,
        filter_name: &str,
        extensions: &[&str],
    ) -> Result<Option<Box<dyn ReadSeek>>, String> {
        let mut dialog = self.app.dialog().file().add_filter(filter_name, extensions);
        if let Some(window) = self.app.get_webview_window(MAIN_WINDOW) {
            dialog = dialog.set_parent(&window);
        }
        // Runs on a command thread, never the UI thread (see `commands.rs`).
        let Some(chosen) = dialog.blocking_pick_file() else {
            return Ok(None);
        };
        let path = chosen
            .into_path()
            .map_err(|e| format!("the chosen file is not a file path: {e}"))?;
        // Opened read-only; the error leaves out the path, which can name the user.
        let file = fs::File::open(&path).map_err(|e| format!("cannot open the file: {e}"))?;
        Ok(Some(Box::new(file)))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::write_whole;

    #[test]
    fn a_report_replaces_the_old_one_only_when_it_is_complete() {
        let dir = std::env::temp_dir().join(format!("veyra-report-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("folder");
        let report = dir.join("report.csv");
        for text in ["first", "second"] {
            write_whole(&report, text.as_bytes()).expect("written");
            assert_eq!(fs::read_to_string(&report).expect("a report"), text);
        }
        // A folder is in the way: nothing is left behind.
        let folder = dir.join("folder");
        fs::create_dir_all(folder.join("content")).expect("folder");
        assert!(write_whole(&folder, b"x").is_err());
        assert_eq!(fs::read_dir(&dir).expect("folder").count(), 2);
        fs::remove_dir_all(&dir).expect("cleaned up");
    }
}
