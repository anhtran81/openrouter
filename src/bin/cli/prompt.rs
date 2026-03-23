// Stub: will be replaced by Plan 24-01 implementation.
// CliMode and RouterPrompt are defined here for compilation.

use reedline::{Prompt, PromptHistorySearch};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum CliMode {
    #[default]
    Exec,
    Config,
}

pub struct RouterPrompt {
    pub mode: CliMode,
}

impl Prompt for RouterPrompt {
    fn render_prompt_left(&self) -> std::borrow::Cow<str> {
        match self.mode {
            CliMode::Exec => std::borrow::Cow::Borrowed("openrouter"),
            CliMode::Config => std::borrow::Cow::Borrowed("openrouter(config)"),
        }
    }

    fn render_prompt_right(&self) -> std::borrow::Cow<str> {
        std::borrow::Cow::Borrowed("")
    }

    fn render_prompt_indicator(&self, _edit_mode: reedline::PromptEditMode) -> std::borrow::Cow<str> {
        std::borrow::Cow::Borrowed("# ")
    }

    fn render_prompt_multiline_indicator(&self) -> std::borrow::Cow<str> {
        std::borrow::Cow::Borrowed("... ")
    }

    fn render_prompt_history_search_indicator(
        &self,
        _history_search: PromptHistorySearch,
    ) -> std::borrow::Cow<str> {
        std::borrow::Cow::Borrowed("(search) ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exec_prompt_text() {
        let prompt = RouterPrompt { mode: CliMode::Exec };
        assert_eq!(prompt.render_prompt_left(), "openrouter");
    }

    #[test]
    fn test_config_prompt_text() {
        let prompt = RouterPrompt { mode: CliMode::Config };
        assert_eq!(prompt.render_prompt_left(), "openrouter(config)");
    }

    #[test]
    fn test_cli_mode_default_is_exec() {
        assert_eq!(CliMode::default(), CliMode::Exec);
    }
}
