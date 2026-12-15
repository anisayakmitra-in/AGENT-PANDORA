#![forbid(unsafe_code)]

pub mod client;
pub mod failover;
pub mod google_adk_live;
pub mod inference_policy;
pub mod manifest;
pub mod proxy;
pub mod structured_output;

pub use client::{
    ChatMessage, HttpProvider, MessageRole, ModelRequest, ModelResponse, PromptCacheTtl, Provider,
    ProviderError, TokenUsage, ToolCall, ToolSchema, TraceMetadata,
};
pub use failover::FailoverProvider;
pub use google_adk_live::{
    AdkClient, AdkContent, AdkEvent, AdkPart, AdkProvider, AdkRunRequest, GeminiInteractionsClient,
    GeminiInteractionsProvider, GeminiLiveServerEvent, adk_request_from_model_request,
    build_live_client_content, build_live_setup_message, gemini_live_websocket_url,
    model_response_from_adk_events, model_response_from_interaction_bytes, parse_live_server_event,
};
pub use inference_policy::{
    BackendCapabilities, CacheClass, InferenceObservation, InferencePolicy, InferenceRecord,
    KvCacheOwnership,
};
pub use manifest::{ManifestError, ModelId, ProviderId, ProviderManifest, ProviderProtocol};
pub use proxy::{build_proxy_from_spec, proxy_client_builder, resolve_proxy};
pub use structured_output::{
    FallbackPolicy, RepairError, Repairer, SchemaError, StructuredOutputError,
    StructuredOutputErrorKind, ValidatedOutput, ValidationOutcome, parse_and_validate,
};
