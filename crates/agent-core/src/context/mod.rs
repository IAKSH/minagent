pub mod compress;
pub mod estimate;

use serde::Serialize;

use crate::config::Config;
use crate::llm::ToolSpec;
use crate::model::ResolvedModel;
use crate::session::Session;

#[derive(Clone, Debug, Serialize)]
pub struct ContextStats {
    pub estimated_tokens: usize,
    pub context_window: u32,
    pub threshold_tokens: usize,
    pub usage_ratio: f32,
    pub message_count: usize,
    pub summary_tokens: usize,
    pub tool_count: usize,
    pub prompt_tokens_total: u64,
    pub completion_tokens_total: u64,
    pub last_prompt_tokens: Option<u32>,
    pub last_completion_tokens: Option<u32>,
    pub llm_calls: u64,
    pub tool_calls: u64,
    pub compactions: u64,
    pub compaction_tokens: u64,
}

pub fn threshold_tokens(config: &Config, model: &ResolvedModel) -> usize {
    let available = (model.context_window as f32 - model.max_output_tokens as f32)
        .max(1.0);
    (available * config.context.compression_threshold) as usize
}

pub fn stats_for(
    session: &Session,
    config: &Config,
    model: &ResolvedModel,
    system_prompt: &str,
    tools: &[ToolSpec],
) -> ContextStats {
    let estimated_tokens = estimate::estimate_request(
        system_prompt,
        session.summary.as_deref(),
        &session.messages,
        tools,
        model.supports_images,
    );
    let threshold = threshold_tokens(config, model);
    ContextStats {
        estimated_tokens,
        context_window: model.context_window,
        threshold_tokens: threshold,
        usage_ratio: estimated_tokens as f32 / model.context_window.max(1) as f32,
        message_count: session.messages.len(),
        summary_tokens: session
            .summary
            .as_deref()
            .map(estimate::estimate_tokens)
            .unwrap_or(0),
        tool_count: tools.len(),
        prompt_tokens_total: session.stats.prompt_tokens_total,
        completion_tokens_total: session.stats.completion_tokens_total,
        last_prompt_tokens: session.stats.last_prompt_tokens,
        last_completion_tokens: session.stats.last_completion_tokens,
        llm_calls: session.stats.llm_calls,
        tool_calls: session.stats.tool_calls,
        compactions: session.stats.compactions,
        compaction_tokens: session.stats.compaction_tokens,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn threshold_and_stats_use_the_selected_model_window() {
        let mut config = Config::default();
        config.context.compression_threshold = 0.5;
        let selection = config.default_selection().unwrap();
        let mut model = config.resolve_model(&selection).unwrap();
        model.context_window = 10_000;
        model.max_output_tokens = 2_000;
        assert_eq!(threshold_tokens(&config, &model), 4_000);
        let session = Session::new("/tmp");
        let stats = stats_for(&session, &config, &model, "system", &[]);
        assert_eq!(stats.context_window, 10_000);
        assert_eq!(stats.threshold_tokens, 4_000);
    }
}
