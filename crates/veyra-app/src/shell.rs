//! What the application asks of the desktop shell besides data.

use crate::error::ApiError;

/// Controls the running application (implemented by the shell).
pub trait AppControl: Send + Sync {
    /// Restarts Veyra, for example to apply a restored backup before anything opens the
    /// database.
    fn restart(&self);
    /// Asks the user in a dialog of the operating system, which nothing running in the
    /// dashboard can answer. Returns whether they agreed.
    fn confirm(&self, question: &Question) -> bool;
}

/// A question about a step that removes or replaces stored data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub title: &'static str,
    pub message: String,
    /// The button that agrees, named after what it does.
    pub agree: &'static str,
}

/// A count with its digits in groups of three, like the text around it in English.
pub(crate) fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (position, digit) in digits.chars().enumerate() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// Goes on only when the user agrees.
pub(crate) fn confirmed(control: &dyn AppControl, question: &Question) -> Result<(), ApiError> {
    if control.confirm(question) {
        return Ok(());
    }
    Err(ApiError::Validation {
        message: "nothing was changed, because it was not confirmed".to_owned(),
    })
}

/// Asks the user to choose a file to read (implemented by the shell, with the operating
/// system's open dialog, so the dashboard never names a path).
pub trait FilePicker: Send + Sync {
    /// Shows the dialog, offering files with one of `extensions` under `filter_name`,
    /// and opens the chosen file. Returns `None` when the user cancels.
    ///
    /// # Errors
    /// Returns a description of the failure when the chosen file cannot be opened.
    fn pick(
        &self,
        filter_name: &str,
        extensions: &[&str],
    ) -> Result<Option<Box<dyn veyra_domain::import::ReadSeek>>, String>;
}

#[cfg(test)]
mod tests {
    use super::grouped;

    #[test]
    fn counts_are_grouped_by_three_digits() {
        let texts = [0, 999, 1_000, 33_558, 1_234_567].map(grouped);
        assert_eq!(texts, ["0", "999", "1,000", "33,558", "1,234,567"]);
    }
}
