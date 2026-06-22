//! # walletlens-ai
//!
//! The generative-AI layer for WalletLens. It defines the [`AnomalyExplainer`]
//! port and ships two implementations:
//!
//! - [`HeuristicExplainer`] — deterministic, template-driven, always available
//!   (the default and the fallback);
//! - [`LlmExplainer`] (feature `llm`) — an OpenAI-compatible chat backend that
//!   produces richer prose and **degrades gracefully to the heuristic** on any
//!   error, so the network is never on the critical path.
//!
//! The crate depends only on `walletlens-types` and `walletlens-resilience`.

#![forbid(unsafe_code)]

mod error;
mod explainer;

#[cfg(feature = "llm")]
mod llm;

pub use error::AiError;
pub use explainer::{AnomalyExplainer, Explanation, HeuristicExplainer};

#[cfg(feature = "llm")]
pub use llm::{LlmConfig, LlmExplainer};

/// Which explainer backend to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdvisorMode {
    /// Deterministic templates, no network.
    #[default]
    Heuristic,
    /// LLM-backed with heuristic fallback.
    Llm,
}

impl AdvisorMode {
    /// A stable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            AdvisorMode::Heuristic => "heuristic",
            AdvisorMode::Llm => "llm",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_labels() {
        assert_eq!(AdvisorMode::Heuristic.label(), "heuristic");
        assert_eq!(AdvisorMode::Llm.label(), "llm");
        assert_eq!(AdvisorMode::default(), AdvisorMode::Heuristic);
    }
}
