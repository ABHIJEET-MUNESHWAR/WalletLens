//! Optional LLM-backed anomaly explainer (feature `llm`).
//!
//! Wraps an OpenAI-compatible chat-completions endpoint to produce richer
//! natural-language explanations than the templates. Every call is guarded by a
//! timeout and bounded retries ([`walletlens_resilience`]), and **any** failure
//! — disabled key, transport error, timeout, or malformed response — degrades
//! gracefully to the deterministic [`HeuristicExplainer`]. The network is never
//! on the critical path.

use std::time::Duration;

use async_trait::async_trait;

use walletlens_resilience::{retry_if, with_timeout, RetryPolicy};
use walletlens_types::AnomalySignal;

use crate::error::AiError;
use crate::explainer::{AnomalyExplainer, Explanation, HeuristicExplainer};

const SYSTEM_PROMPT: &str = "You are a Solana on-chain risk analyst. Given a \
detected anomaly with its evidence, explain in plain language what it means for \
an investor or compliance reviewer and recommend one concrete action. Respond \
ONLY with a JSON object.";

/// Connection + behaviour settings for [`LlmExplainer`].
#[derive(Clone, Debug)]
pub struct LlmConfig {
    /// Chat-completions endpoint URL.
    pub endpoint: String,
    /// Model identifier.
    pub model: String,
    /// Bearer API key. Empty disables the network path (always falls back).
    pub api_key: String,
    /// Per-attempt deadline.
    pub timeout: Duration,
    /// Total attempts (including the first).
    pub max_retries: u32,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            endpoint: String::from("https://api.openai.com/v1/chat/completions"),
            model: String::from("gpt-4o-mini"),
            api_key: String::new(),
            timeout: Duration::from_secs(4),
            max_retries: 2,
        }
    }
}

/// LLM explainer that falls back to heuristics on any failure.
#[derive(Clone, Debug)]
pub struct LlmExplainer {
    http: reqwest::Client,
    config: LlmConfig,
    fallback: HeuristicExplainer,
}

impl LlmExplainer {
    /// Build the explainer and its HTTP client.
    ///
    /// # Errors
    /// Returns [`AiError::Provider`] if the HTTP client cannot be constructed.
    pub fn new(config: LlmConfig) -> Result<Self, AiError> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .build()
            .map_err(|e| AiError::Provider(e.to_string()))?;
        Ok(Self {
            http,
            config,
            fallback: HeuristicExplainer,
        })
    }

    async fn call_model(&self, signal: &AnomalySignal) -> Result<Explanation, AiError> {
        if self.config.api_key.is_empty() {
            return Err(AiError::Disabled);
        }
        let user = build_user_prompt(signal);
        let policy = RetryPolicy {
            max_attempts: self.config.max_retries.max(1),
            ..RetryPolicy::default()
        };
        retry_if(
            &policy,
            |_attempt| async {
                match with_timeout(self.config.timeout, self.request_once(&user)).await {
                    Ok(inner) => inner,
                    Err(_elapsed) => Err(AiError::Timeout),
                }
            },
            |e| matches!(e, AiError::Provider(_) | AiError::Timeout),
        )
        .await
    }

    async fn request_once(&self, user: &str) -> Result<Explanation, AiError> {
        let req = ChatRequest {
            model: self.config.model.clone(),
            messages: vec![
                ChatMessage {
                    role: "system",
                    content: SYSTEM_PROMPT.to_string(),
                },
                ChatMessage {
                    role: "user",
                    content: user.to_string(),
                },
            ],
            temperature: 0.2,
            response_format: ResponseFormat {
                kind: "json_object",
            },
        };

        let resp = self
            .http
            .post(&self.config.endpoint)
            .bearer_auth(&self.config.api_key)
            .json(&req)
            .send()
            .await
            .map_err(|e| AiError::Provider(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(AiError::Provider(format!("status {}", resp.status())));
        }

        let parsed: ChatResponse = resp
            .json()
            .await
            .map_err(|e| AiError::Decode(e.to_string()))?;
        let content = parsed
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| AiError::Decode("empty choices".to_string()))?
            .message
            .content;
        let advice: ModelExplanation =
            serde_json::from_str(content.trim()).map_err(|e| AiError::Decode(e.to_string()))?;
        Ok(Explanation {
            summary: advice.summary,
            recommended_action: advice.recommended_action,
            confidence: advice.confidence.clamp(0.0, 1.0),
        })
    }
}

#[async_trait]
impl AnomalyExplainer for LlmExplainer {
    async fn explain(&self, signal: &AnomalySignal) -> Result<Explanation, AiError> {
        match self.call_model(signal).await {
            Ok(explanation) => {
                tracing::info!(
                    confidence = explanation.confidence,
                    "llm explanation accepted"
                );
                Ok(explanation)
            }
            Err(err) => {
                tracing::warn!(error = %err, "llm explainer failed; using heuristic fallback");
                Ok(self.fallback.describe(signal))
            }
        }
    }
}

fn build_user_prompt(signal: &AnomalySignal) -> String {
    format!(
        "AnomalyKind: {kind}\nSeverity: {severity}\nSubject: {subject}\nEvidence: {detail}\n\n\
         Return a JSON object with keys: \"summary\" (string), \
         \"recommended_action\" (string), \"confidence\" (0..1).",
        kind = signal.kind.label(),
        severity = signal.severity.label(),
        subject = signal.subject,
        detail = signal.detail,
    )
}

// --- wire types ---

#[derive(serde::Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
    response_format: ResponseFormat,
}

#[derive(serde::Serialize)]
struct ChatMessage {
    role: &'static str,
    content: String,
}

#[derive(serde::Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(serde::Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(serde::Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(serde::Deserialize)]
struct ResponseMessage {
    content: String,
}

#[derive(serde::Deserialize)]
struct ModelExplanation {
    summary: String,
    recommended_action: String,
    #[serde(default)]
    confidence: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use walletlens_types::{AnomalyKind, Severity};

    fn signal() -> AnomalySignal {
        AnomalySignal {
            kind: AnomalyKind::RugPull,
            severity: Severity::Critical,
            subject: "Mint111".to_string(),
            detail: "single wallet controls 95% of volume".to_string(),
            detected_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn default_config_is_disabled() {
        assert!(LlmConfig::default().api_key.is_empty());
    }

    #[tokio::test]
    async fn disabled_key_falls_back_to_heuristic() {
        let explainer = LlmExplainer::new(LlmConfig::default()).unwrap();
        // No API key => call_model errors Disabled => heuristic fallback used.
        let e = explainer.explain(&signal()).await.unwrap();
        assert!(e.summary.contains("rug-pull"));
    }

    #[test]
    fn user_prompt_includes_evidence() {
        let p = build_user_prompt(&signal());
        assert!(p.contains("rug_pull"));
        assert!(p.contains("95%"));
    }
}
