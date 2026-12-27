#![forbid(unsafe_code)]

//! Pure Rust LLM protocol translation bridges between:
//! - OpenAI Chat Completions (`/v1/chat/completions`)
//! - Anthropic Messages (`/v1/messages`)
//! - OpenAI Responses (`/v1/responses`)
//!
//! Performs zero network I/O and never panics on malformed input.

use serde_json::{Value, json};

/// Translates an OpenAI Chat Completions request body into an Anthropic Messages request body.
pub fn translate_chat_to_anthropic(chat_req: &Value) -> Result<Value, String> {
    let model = chat_req
        .get("model")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing 'model' field in chat request".to_string())?;
    let messages = chat_req
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing 'messages' array in chat request".to_string())?;

    let mut system_parts = Vec::new();
    let mut anthropic_messages = Vec::new();

    for msg in messages {
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
        let content = msg.get("content").and_then(Value::as_str).unwrap_or("");
        if role == "system" {
            if !content.is_empty() {
                system_parts.push(content);
            }
            continue;
        }
        let mapped_role = if role == "assistant" {
            "assistant"
        } else {
            "user"
        };
        let mut blocks = Vec::new();
        if !content.is_empty() {
            blocks.push(json!({ "type": "text", "text": content }));
        }
        if let Some(tool_calls) = msg.get("tool_calls").and_then(Value::as_array) {
            for tc in tool_calls {
                let id = tc.get("id").and_then(Value::as_str).unwrap_or("call_0");
                let func = tc.get("function");
                let name = func
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let raw_args = func
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                let input: Value = serde_json::from_str(raw_args).unwrap_or_else(|_| json!({}));
                blocks.push(json!({
                    "type": "tool_use",
                    "id": id,
                    "name": name,
                    "input": input,
                }));
            }
        }
        anthropic_messages.push(json!({
            "role": mapped_role,
            "content": blocks,
        }));
    }

    let max_tokens = chat_req
        .get("max_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(1024);

    let mut out = json!({
        "model": model,
        "max_tokens": max_tokens,
        "messages": anthropic_messages,
    });
    if !system_parts.is_empty() {
        out["system"] = json!(system_parts.join("\n\n"));
    }
    if let Some(temp) = chat_req.get("temperature").and_then(Value::as_f64) {
        out["temperature"] = json!(temp);
    }
    if let Some(stream) = chat_req.get("stream").and_then(Value::as_bool) {
        out["stream"] = json!(stream);
    }
    Ok(out)
}

/// Translates an Anthropic Messages response body into an OpenAI Chat Completions response body.
pub fn translate_anthropic_to_chat(resp: &Value) -> Result<Value, String> {
    let model = resp
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("anthropic");
    let content = resp
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing 'content' array in anthropic response".to_string())?;

    let mut text_parts = Vec::new();
    let mut tool_calls = Vec::new();

    for block in content {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(t) = block.get("text").and_then(Value::as_str) {
                    text_parts.push(t);
                }
            }
            Some("tool_use") => {
                let id = block.get("id").and_then(Value::as_str).unwrap_or("call_0");
                let name = block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": input.to_string(),
                    }
                }));
            }
            _ => {}
        }
    }

    let mut message = json!({
        "role": "assistant",
        "content": if text_parts.is_empty() { Value::Null } else { json!(text_parts.join("")) },
    });
    if !tool_calls.is_empty() {
        message["tool_calls"] = json!(tool_calls);
    }

    let finish_reason = match resp.get("stop_reason").and_then(Value::as_str) {
        Some("tool_use") => "tool_calls",
        Some("max_tokens") => "length",
        _ => "stop",
    };

    Ok(json!({
        "id": resp.get("id").and_then(Value::as_str).unwrap_or("chatcmpl-bridge"),
        "object": "chat.completion",
        "model": model,
        "choices": [{
            "index": 0,
            "message": message,
            "finish_reason": finish_reason,
        }],
    }))
}

/// Translates an OpenAI Chat Completions request body into an OpenAI Responses request body.
pub fn translate_chat_to_responses(chat_req: &Value) -> Result<Value, String> {
    let model = chat_req
        .get("model")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing 'model' field in chat request".to_string())?;
    let messages = chat_req
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing 'messages' array in chat request".to_string())?;

    let mut instructions = Vec::new();
    let mut input_items = Vec::new();

    for msg in messages {
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
        let content = msg.get("content").and_then(Value::as_str).unwrap_or("");
        if role == "system" {
            if !content.is_empty() {
                instructions.push(content);
            }
            continue;
        }
        input_items.push(json!({
            "role": role,
            "content": content,
        }));
    }

    let mut out = json!({
        "model": model,
        "input": input_items,
    });
    if !instructions.is_empty() {
        out["instructions"] = json!(instructions.join("\n\n"));
    }
    if let Some(max_tokens) = chat_req.get("max_tokens").and_then(Value::as_u64) {
        out["max_output_tokens"] = json!(max_tokens);
    }
    Ok(out)
}

/// Translates an OpenAI Responses response body into an OpenAI Chat Completions response body.
pub fn translate_responses_to_chat(resp: &Value) -> Result<Value, String> {
    let model = resp
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("responses");
    let output = resp
        .get("output")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing 'output' array in responses payload".to_string())?;

    let mut text_parts = Vec::new();
    let mut tool_calls = Vec::new();

    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                if let Some(content) = item.get("content").and_then(Value::as_array) {
                    for part in content {
                        if let Some(t) = part.get("text").and_then(Value::as_str) {
                            text_parts.push(t);
                        }
                    }
                }
            }
            Some("function_call") => {
                let id = item
                    .get("call_id")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("call_0");
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                let args = item
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("{}");
                tool_calls.push(json!({
                    "id": id,
                    "type": "function",
                    "function": {
                        "name": name,
                        "arguments": args,
                    }
                }));
            }
            _ => {}
        }
    }

    let mut message = json!({
        "role": "assistant",
        "content": if text_parts.is_empty() { Value::Null } else { json!(text_parts.join("")) },
    });
    if !tool_calls.is_empty() {
        message["tool_calls"] = json!(tool_calls);
    }

    Ok(json!({
        "id": resp.get("id").and_then(Value::as_str).unwrap_or("chatcmpl-resp"),
        "object": "chat.completion",
        "model": model,
        "choices": [{
            "index": 0,
            "message": message,
            "finish_reason": if tool_calls.is_empty() { "stop" } else { "tool_calls" },
        }],
    }))
}

/// Target/source wire format for protocol bridge dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireFormat {
    OpenAiChat,
    AnthropicMessages,
    OpenAiResponses,
}

/// Dispatch an OpenAI Chat request to the given target wire format.
pub fn translate_request_for_protocol(
    target: WireFormat,
    chat_req: &Value,
) -> Result<Value, String> {
    match target {
        WireFormat::OpenAiChat => Ok(chat_req.clone()),
        WireFormat::AnthropicMessages => translate_chat_to_anthropic(chat_req),
        WireFormat::OpenAiResponses => translate_chat_to_responses(chat_req),
    }
}

/// Dispatch a provider response back into OpenAI Chat Completions format.
pub fn translate_response_for_protocol(source: WireFormat, resp: &Value) -> Result<Value, String> {
    match source {
        WireFormat::OpenAiChat => Ok(resp.clone()),
        WireFormat::AnthropicMessages => translate_anthropic_to_chat(resp),
        WireFormat::OpenAiResponses => translate_responses_to_chat(resp),
    }
}

/// Translate a single streaming SSE JSON payload into an OpenAI Chat delta chunk.
/// Returns `Ok(None)` for control/keepalive events that carry no assistant text.
pub fn translate_sse_delta_to_chat_chunk(
    source: WireFormat,
    event_payload: &Value,
) -> Result<Option<Value>, String> {
    match source {
        WireFormat::OpenAiChat => Ok(Some(event_payload.clone())),
        WireFormat::AnthropicMessages => match event_payload.get("type").and_then(Value::as_str) {
            Some("content_block_delta") => {
                let text = event_payload
                    .get("delta")
                    .and_then(|d| d.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if text.is_empty() {
                    return Ok(None);
                }
                Ok(Some(json!({
                    "object": "chat.completion.chunk",
                    "choices": [{
                        "index": 0,
                        "delta": { "content": text },
                        "finish_reason": Value::Null,
                    }],
                })))
            }
            Some("message_stop") => Ok(Some(json!({
                "object": "chat.completion.chunk",
                "choices": [{
                    "index": 0,
                    "delta": {},
                    "finish_reason": "stop",
                }],
            }))),
            _ => Ok(None),
        },
        WireFormat::OpenAiResponses => match event_payload.get("type").and_then(Value::as_str) {
            Some("response.output_text.delta") => {
                let text = event_payload
                    .get("delta")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if text.is_empty() {
                    return Ok(None);
                }
                Ok(Some(json!({
                    "object": "chat.completion.chunk",
                    "choices": [{
                        "index": 0,
                        "delta": { "content": text },
                        "finish_reason": Value::Null,
                    }],
                })))
            }
            Some("response.completed") => Ok(Some(json!({
                "object": "chat.completion.chunk",
                "choices": [{
                    "index": 0,
                    "delta": {},
                    "finish_reason": "stop",
                }],
            }))),
            _ => Ok(None),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_to_anthropic_preserves_system_and_tool_calls() {
        let req = json!({
            "model": "claude-sonnet",
            "max_tokens": 256,
            "messages": [
                { "role": "system", "content": "Be concise." },
                { "role": "user", "content": "Read file" },
                {
                    "role": "assistant",
                    "content": "",
                    "tool_calls": [{
                        "id": "tc_1",
                        "function": { "name": "read_file", "arguments": "{\"path\":\"a.rs\"}" }
                    }]
                }
            ]
        });
        let out = translate_chat_to_anthropic(&req).expect("translate");
        assert_eq!(out["system"], "Be concise.");
        assert_eq!(out["messages"].as_array().unwrap().len(), 2);
        assert_eq!(out["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(out["messages"][1]["content"][0]["input"]["path"], "a.rs");
    }

    #[test]
    fn anthropic_response_to_chat_preserves_text_and_tool_use() {
        let resp = json!({
            "id": "msg_1",
            "model": "claude-sonnet",
            "stop_reason": "tool_use",
            "content": [
                { "type": "text", "text": "Checking..." },
                { "type": "tool_use", "id": "tu_9", "name": "run_cmd", "input": { "cmd": "ls" } }
            ]
        });
        let chat = translate_anthropic_to_chat(&resp).expect("translate");
        assert_eq!(chat["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(chat["choices"][0]["message"]["content"], "Checking...");
        assert_eq!(
            chat["choices"][0]["message"]["tool_calls"][0]["function"]["name"],
            "run_cmd"
        );
    }

    #[test]
    fn chat_and_responses_roundtrip_core_fields() {
        let req = json!({
            "model": "gpt-4o-mini",
            "max_tokens": 128,
            "messages": [
                { "role": "system", "content": "Rules" },
                { "role": "user", "content": "Hello" }
            ]
        });
        let mapped = translate_chat_to_responses(&req).expect("chat->responses");
        assert_eq!(mapped["instructions"], "Rules");
        assert_eq!(mapped["max_output_tokens"], 128);

        let resp = json!({
            "id": "resp_1",
            "model": "gpt-4o-mini",
            "output": [
                { "type": "message", "content": [{ "type": "output_text", "text": "Hi!" }] },
                { "type": "function_call", "call_id": "fc_1", "name": "ping", "arguments": "{}" }
            ]
        });
        let chat = translate_responses_to_chat(&resp).expect("responses->chat");
        assert_eq!(chat["choices"][0]["message"]["content"], "Hi!");
        assert_eq!(chat["choices"][0]["message"]["tool_calls"][0]["id"], "fc_1");
    }

    #[test]
    fn wire_format_dispatch_and_sse_deltas() {
        let req =
            json!({ "model": "claude-sonnet", "messages": [{ "role": "user", "content": "Hi" }] });
        let out =
            translate_request_for_protocol(WireFormat::AnthropicMessages, &req).expect("dispatch");
        assert_eq!(out["model"], "claude-sonnet");

        let a_delta = json!({ "type": "content_block_delta", "delta": { "text": "Hel" } });
        let chunk = translate_sse_delta_to_chat_chunk(WireFormat::AnthropicMessages, &a_delta)
            .expect("sse")
            .expect("some chunk");
        assert_eq!(chunk["choices"][0]["delta"]["content"], "Hel");

        let r_delta = json!({ "type": "response.output_text.delta", "delta": "lo!" });
        let chunk2 = translate_sse_delta_to_chat_chunk(WireFormat::OpenAiResponses, &r_delta)
            .expect("sse")
            .expect("some chunk");
        assert_eq!(chunk2["choices"][0]["delta"]["content"], "lo!");

        let r_done = json!({ "type": "response.completed" });
        let done_chunk = translate_sse_delta_to_chat_chunk(WireFormat::OpenAiResponses, &r_done)
            .expect("sse")
            .expect("done chunk");
        assert_eq!(done_chunk["choices"][0]["finish_reason"], "stop");

        let ping = json!({ "type": "ping" });
        assert!(
            translate_sse_delta_to_chat_chunk(WireFormat::AnthropicMessages, &ping)
                .unwrap()
                .is_none()
        );
    }
}
