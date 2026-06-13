# openai_compat_provider (draft)

Draft for the slice that collapses the per-vendor cheap-model verifier
providers into one. Gate-ignored until promoted. The realizing slice
(#2024) promotes the `## OpenAiCompatProvider` section below into
`registry.md` **with** the new `pub` type, and in the same PR deletes
`registry.md ## GrokProvider` and `## MistralProvider` (their backing
`pub` structs are removed). Governing EPIC: #2023.

## OpenAiCompatProvider

The single OpenAI-compatible cheap-model verifier provider. Implements
`AcVerifierProvider` by delegating to the shared `openai_compat_chat`
helper. Configured entirely from one canonical cheap-model env contract —
`CHEAP_MODEL_URL` (endpoint, required), `CHEAP_MODEL_API_KEY` (bearer
key), `CHEAP_MODEL` (model id, required; no compiled-in vendor default) —
read at construction by `from_env()`, which errors naming
`CHEAP_MODEL_URL` when unset. The key is forwarded to the curl child via
env + the `Authorization: Bearer` header on stdin, never in argv.

Vendor identity (xAI Grok, Mistral, or any future OpenAI-compatible cheap
model) is **deployment configuration, not code**: each `ac-verifier-*`
role injects its own `CHEAP_MODEL_*` values via `passthru_env`, and all
run the one `ac_verifier_openai_compat` binary. This collapses the former
per-vendor `GrokProvider` / `MistralProvider` — and their
`XAI_API_URL` / `MISTRAL_API_URL` split-brain — into one type: two
providers were one concept written twice.

Distinct from `GeminiProvider` and `ClaudeProvider`, which speak
non-OpenAI APIs and keep their own provider impls.
