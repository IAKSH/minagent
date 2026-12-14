//! Optional live smoke test against an OpenAI-compatible endpoint.
//!
//! ```bash
//! MINAGENT_TEST_API_KEY=... MINAGENT_TEST_BASE_URL=http://localhost:8082/v1 \
//! MINAGENT_TEST_MODEL=qwen4-35b-a3b-balanced \
//! cargo run -p minagent-core --example live_smoke
//! ```

use std::sync::Arc;

use minagent_core::agent::{Agent, TurnInput, TurnSink};
use minagent_core::config::{Config, ProviderConfig};
use minagent_core::llm::openai::OpenAiClient;
use minagent_core::session::Session;
use minagent_core::tools::ToolRegistry;
use minagent_core::AgentEvent;
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base_url =
        std::env::var("MINAGENT_TEST_BASE_URL").unwrap_or_else(|_| "http://localhost:8082/v1".into());
    let api_key = std::env::var("MINAGENT_TEST_API_KEY")?;
    let model = std::env::var("MINAGENT_TEST_MODEL")
        .unwrap_or_else(|_| "qwen4-35b-a3b-balanced".into());

    let mut config = Config::default();
    config.provider = ProviderConfig {
        base_url,
        api_key: String::new(),
        model,
        temperature: 0.3,
        max_output_tokens: 512,
        reasoning_effort: None,
        extra_body: None,
        include_usage: true,
    };

    let client = OpenAiClient::new(&config.provider)?.with_api_key(api_key);
    let agent = Agent::new(
        config,
        Arc::new(client),
        ToolRegistry::new(Vec::new()),
        Vec::new(),
    );
    let mut session = Session::new(std::env::temp_dir().display().to_string());
    let mut sink = TurnSink::new(
        |event| match &event {
            AgentEvent::AssistantDelta { text } => print!("{text}"),
            AgentEvent::ReasoningDelta { text } => eprint!("{text}"),
            AgentEvent::Notice { level, message } => eprintln!("\n[{level}] {message}"),
            _ => {}
        },
        |_| {},
    );
    let outcome = agent
        .run_turn(
            &mut session,
            TurnInput::message("请用中文回答：先简短思考，再说明 1+1 等于几。"),
            &mut sink,
            CancellationToken::new(),
        )
        .await?;

    println!("\n--- smoke result ---");
    println!("iterations={} canceled={}", outcome.iterations, outcome.canceled);
    if let Some(last) = session.messages.last() {
        println!("message_count={}", session.messages.len());
        println!("content={:?}", last.content);
        println!("reasoning={:?}", last.reasoning);
    }
    Ok(())
}

