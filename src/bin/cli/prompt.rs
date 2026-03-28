use reedline::{Prompt, PromptEditMode, PromptHistorySearch, PromptHistorySearchStatus};
use std::borrow::Cow;

/// CLI mode: exec mode (default) or config mode (entered via "configure terminal").
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum CliMode {
    #[default]
    Exec,
    Config,
}

/// Reedline prompt that renders mode-aware text.
pub struct RouterPrompt {
    pub mode: CliMode,
}

impl Prompt for RouterPrompt {
    fn render_prompt_left(&self) -> Cow<'_, str> {
        match self.mode {
            CliMode::Exec => Cow::Borrowed("openrouter"),
            CliMode::Config => Cow::Borrowed("openrouter(config)"),
        }
    }

    fn render_prompt_right(&self) -> Cow<'_, str> {
        Cow::Borrowed("")
    }

    fn render_prompt_indicator(&self, _edit_mode: PromptEditMode) -> Cow<'_, str> {
        Cow::Borrowed("# ")
    }

    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
        Cow::Borrowed("... ")
    }

    fn render_prompt_history_search_indicator(
        &self,
        history_search: PromptHistorySearch,
    ) -> Cow<'_, str> {
        let indicator = match history_search.status {
            PromptHistorySearchStatus::Passing => "(search) ",
            PromptHistorySearchStatus::Failing => "(failing search) ",
        };
        Cow::Borrowed(indicator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reedline::PromptEditMode;

    #[test]
    fn test_exec_prompt_text() {
        let prompt = RouterPrompt {
            mode: CliMode::Exec,
        };
        assert_eq!(prompt.render_prompt_left(), "openrouter");
    }

    #[test]
    fn test_config_prompt_text() {
        let prompt = RouterPrompt {
            mode: CliMode::Config,
        };
        assert_eq!(prompt.render_prompt_left(), "openrouter(config)");
    }

    #[test]
    fn test_cli_mode_default_is_exec() {
        assert_eq!(CliMode::default(), CliMode::Exec);
    }

    #[test]
    fn test_prompt_indicator_is_hash_space() {
        let prompt = RouterPrompt {
            mode: CliMode::Exec,
        };
        assert_eq!(
            prompt.render_prompt_indicator(PromptEditMode::Default),
            "# "
        );
    }

    #[test]
    fn test_prompt_right_is_empty() {
        let prompt = RouterPrompt {
            mode: CliMode::Exec,
        };
        assert_eq!(prompt.render_prompt_right(), "");
    }
}
