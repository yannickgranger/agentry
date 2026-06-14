//! Pluggable LLM providers for ac-verifier.

pub trait AcVerifierProvider {
    fn verify(&self, system: &str, user: &str) -> std::io::Result<String>;
}

pub mod claude;
pub use claude::ClaudeProvider;

pub mod gemini;
pub use gemini::GeminiProvider;

pub mod openai_compat;
pub use openai_compat::OpenAiCompatProvider;
