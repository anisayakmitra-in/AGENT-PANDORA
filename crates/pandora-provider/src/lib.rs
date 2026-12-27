#![forbid(unsafe_code)]

pub mod client;
pub mod failover;
pub mod google_adk_live;
pub mod inference_policy;
pub mod manifest;
pub mod protocol_bridge;
pub mod proxy;
pub mod streaming_router;
pub mod structured_output;

pub use client::{
    ChatMessage, HttpProvider, MessageRole, ModelRequest, ModelResponse, PromptCacheTtl, Provider,
    ProviderError, TokenUsage, ToolCall, ToolSchema, TraceMetadata,
};
pub use failover::FailoverProvider;
pub use google_adk_live::{
    AdkClient, AdkContent, AdkEvent, AdkPart, AdkRunRequest, GeminiInteractionsClient,
    adk_request_from_model_request, build_live_setup_message, format_request_transcript,
    gemini_live_websocket_url, model_response_from_adk_events,
    model_response_from_interaction_bytes,
};
pub use inference_policy::{
    BackendCapabilities, CacheClass, InferenceObservation, InferencePolicy, InferenceRecord,
    KvCacheOwnership,
};
pub use manifest::{ManifestError, ModelId, ProviderId, ProviderManifest, ProviderProtocol};
pub use proxy::{build_proxy_from_spec, proxy_client_builder, resolve_proxy};
pub use streaming_router::{
    CircuitState, LagrangianDualRouter, MAX_SSE_FRAME_BYTES, ProviderArmStats,
    ProviderCircuitBreaker, RetryBackoffPolicy, SseFrame, SseParseError, SseStreamParser,
    TokenBucketLimiter,
};
pub use structured_output::{
    FallbackPolicy, RepairError, Repairer, SchemaError, StructuredOutputError,
    StructuredOutputErrorKind, ValidatedOutput, ValidationOutcome, parse_and_validate,
};
