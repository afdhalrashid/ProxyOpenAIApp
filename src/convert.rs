//! Anthropic Messages API <-> OpenAI Chat Completions conversion.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::config::Config;

pub type Ev = (&'static str, Value);

pub fn map_model(cfg: &Config, model: &str) -> String {
    if model.starts_with("gpt-")
        || model.starts_with("o1-")
        || model.starts_with("ep-")
        || model.starts_with("doubao-")
        || model.starts_with("deepseek-")
    {
        return model.to_string();
    }
    let m = model.to_lowercase();
    if m.contains("haiku") {
        cfg.small_model.clone()
    } else if m.contains("sonnet") {
        cfg.middle_model.clone()
    } else {
        cfg.big_model.clone()
    }
}

pub fn system_text(sys: &Value) -> String {
    match sys {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
}

fn tool_result_text(c: &Value) -> String {
    match c {
        Value::Null => "No content provided".into(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(|it| match it {
                Value::String(s) => s.clone(),
                Value::Object(o) => o
                    .get("text")
                    .and_then(|t| t.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| it.to_string()),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string(),
        Value::Object(o) => o
            .get("text")
            .and_then(|t| t.as_str())
            .map(String::from)
            .unwrap_or_else(|| c.to_string()),
        other => other.to_string(),
    }
}

fn image_url(src: &Value) -> Option<String> {
    match src["type"].as_str() {
        Some("base64") => Some(format!(
            "data:{};base64,{}",
            src["media_type"].as_str()?,
            src["data"].as_str()?
        )),
        Some("url") => src["url"].as_str().map(String::from),
        _ => None,
    }
}

/// Convert a Claude user message. tool_result blocks become `tool` messages
/// (emitted first, in order); remaining text/image blocks become a user message.
fn push_user(content: &Value, out: &mut Vec<Value>) {
    match content {
        Value::String(s) => out.push(json!({"role": "user", "content": s})),
        Value::Array(blocks) => {
            let mut parts: Vec<Value> = Vec::new();
            for b in blocks {
                match b["type"].as_str() {
                    Some("tool_result") => out.push(json!({
                        "role": "tool",
                        "tool_call_id": b["tool_use_id"],
                        "content": tool_result_text(&b["content"]),
                    })),
                    Some("text") => parts.push(json!({"type": "text", "text": b["text"]})),
                    Some("image") => {
                        if let Some(url) = image_url(&b["source"]) {
                            parts.push(json!({"type": "image_url", "image_url": {"url": url}}));
                        }
                    }
                    _ => {}
                }
            }
            if parts.is_empty() {
                return;
            }
            if parts.len() == 1 && parts[0]["type"] == "text" {
                out.push(json!({"role": "user", "content": parts[0]["text"]}));
            } else {
                out.push(json!({"role": "user", "content": parts}));
            }
        }
        _ => {}
    }
}

fn push_assistant(content: &Value, out: &mut Vec<Value>) {
    match content {
        Value::String(s) => out.push(json!({"role": "assistant", "content": s})),
        Value::Array(blocks) => {
            let mut text = String::new();
            let mut has_text = false;
            let mut calls: Vec<Value> = Vec::new();
            for b in blocks {
                match b["type"].as_str() {
                    Some("text") => {
                        text.push_str(b["text"].as_str().unwrap_or(""));
                        has_text = true;
                    }
                    Some("tool_use") => calls.push(json!({
                        "id": b["id"],
                        "type": "function",
                        "function": {"name": b["name"], "arguments": b["input"].to_string()},
                    })),
                    _ => {}
                }
            }
            let mut msg = json!({
                "role": "assistant",
                "content": if has_text { json!(text) } else { Value::Null },
            });
            if !calls.is_empty() {
                msg["tool_calls"] = Value::Array(calls);
            }
            out.push(msg);
        }
        _ => out.push(json!({"role": "assistant", "content": null})),
    }
}

/// Build an OpenAI chat-completions request from a Claude Messages request body.
pub fn claude_to_openai(body: &Value, cfg: &Config) -> Result<Value, String> {
    let model = body["model"].as_str().ok_or("missing 'model'")?;
    let msgs_in = body["messages"].as_array().ok_or("missing 'messages'")?;

    let mut messages: Vec<Value> = Vec::new();
    let sys = system_text(&body["system"]);
    if !sys.trim().is_empty() {
        messages.push(json!({"role": "system", "content": sys.trim()}));
    }
    for m in msgs_in {
        match m["role"].as_str() {
            Some("assistant") => push_assistant(&m["content"], &mut messages),
            _ => push_user(&m["content"], &mut messages),
        }
    }

    let requested = body["max_tokens"].as_u64().unwrap_or(cfg.max_tokens_limit);
    let max_tokens = requested
        .max(cfg.min_tokens_limit)
        .min(cfg.max_tokens_limit);

    let stream = body["stream"].as_bool().unwrap_or(false);
    let mut req = json!({
        "model": map_model(cfg, model),
        "messages": messages,
        "max_tokens": max_tokens,
        "stream": stream,
    });
    if stream {
        req["stream_options"] = json!({"include_usage": true});
    }
    if let Some(t) = body.get("temperature").filter(|v| !v.is_null()) {
        req["temperature"] = t.clone();
    }
    if let Some(p) = body.get("top_p").filter(|v| !v.is_null()) {
        req["top_p"] = p.clone();
    }
    if let Some(s) = body.get("stop_sequences").and_then(|v| v.as_array()) {
        if !s.is_empty() {
            req["stop"] = Value::Array(s.clone());
        }
    }

    if let Some(tools) = body["tools"].as_array() {
        let converted: Vec<Value> = tools
            .iter()
            .filter(|t| t["name"].as_str().is_some_and(|n| !n.trim().is_empty()))
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t["name"],
                        "description": t["description"].as_str().unwrap_or(""),
                        "parameters": t["input_schema"],
                    },
                })
            })
            .collect();
        if !converted.is_empty() {
            req["tools"] = Value::Array(converted);
        }
    }

    if let Some(tc) = body.get("tool_choice").filter(|v| v.is_object()) {
        req["tool_choice"] = match tc["type"].as_str() {
            Some("auto") => json!("auto"),
            Some("any") => json!("required"),
            Some("none") => json!("none"),
            Some("tool") if tc["name"].is_string() => json!({
                "type": "function",
                "function": {"name": tc["name"]},
            }),
            _ => json!("auto"),
        };
    }

    Ok(req)
}

fn map_finish(reason: &str) -> &'static str {
    match reason {
        "length" => "max_tokens",
        "tool_calls" | "function_call" => "tool_use",
        _ => "end_turn",
    }
}

fn new_tool_id() -> String {
    format!("toolu_{}", uuid::Uuid::new_v4().simple())
}

/// Convert a non-streaming OpenAI chat-completion response to a Claude message.
pub fn openai_to_claude(resp: &Value, model: &str) -> Value {
    let choice = &resp["choices"][0];
    let msg = &choice["message"];
    let mut content: Vec<Value> = Vec::new();

    if let Some(t) = msg["content"].as_str() {
        content.push(json!({"type": "text", "text": t}));
    }
    if let Some(calls) = msg["tool_calls"].as_array() {
        for c in calls {
            let args = c["function"]["arguments"].as_str().unwrap_or("{}");
            let input: Value =
                serde_json::from_str(args).unwrap_or_else(|_| json!({"raw_arguments": args}));
            content.push(json!({
                "type": "tool_use",
                "id": c["id"].as_str().map(String::from).unwrap_or_else(new_tool_id),
                "name": c["function"]["name"],
                "input": input,
            }));
        }
    }
    if content.is_empty() {
        content.push(json!({"type": "text", "text": ""}));
    }

    let stop = map_finish(choice["finish_reason"].as_str().unwrap_or("stop"));
    let usage = &resp["usage"];
    json!({
        "id": resp["id"].as_str().map(String::from).unwrap_or_else(|| format!("msg_{}", uuid::Uuid::new_v4().simple())),
        "type": "message",
        "role": "assistant",
        "model": model,
        "content": content,
        "stop_reason": stop,
        "stop_sequence": null,
        "usage": {
            "input_tokens": usage["prompt_tokens"].as_u64().unwrap_or(0),
            "output_tokens": usage["completion_tokens"].as_u64().unwrap_or(0),
        },
    })
}

#[derive(Default)]
struct ToolState {
    id: Option<String>,
    name: Option<String>,
    /// Argument fragments received before the content block was opened.
    pending: String,
    /// Claude content-block index once started.
    idx: Option<usize>,
}

/// Stateful converter: OpenAI stream chunks in, Claude SSE events out.
pub struct StreamConv {
    model: String,
    msg_id: String,
    text_idx: Option<usize>,
    next_idx: usize,
    tools: BTreeMap<u64, ToolState>,
    stop: &'static str,
    input_tokens: u64,
    output_tokens: u64,
}

impl StreamConv {
    pub fn new(model: String) -> Self {
        Self {
            model,
            msg_id: format!("msg_{}", uuid::Uuid::new_v4().simple()),
            text_idx: None,
            next_idx: 0,
            tools: BTreeMap::new(),
            stop: "end_turn",
            input_tokens: 0,
            output_tokens: 0,
        }
    }

    pub fn start(&self) -> Vec<Ev> {
        vec![
            (
                "message_start",
                json!({
                    "type": "message_start",
                    "message": {
                        "id": self.msg_id,
                        "type": "message",
                        "role": "assistant",
                        "model": self.model,
                        "content": [],
                        "stop_reason": null,
                        "stop_sequence": null,
                        "usage": {"input_tokens": 0, "output_tokens": 0},
                    },
                }),
            ),
            ("ping", json!({"type": "ping"})),
        ]
    }

    pub fn chunk(&mut self, chunk: &Value) -> Vec<Ev> {
        let mut out: Vec<Ev> = Vec::new();

        if let Some(u) = chunk.get("usage").filter(|u| u.is_object()) {
            self.input_tokens = u["prompt_tokens"].as_u64().unwrap_or(self.input_tokens);
            self.output_tokens = u["completion_tokens"].as_u64().unwrap_or(self.output_tokens);
        }

        let Some(choice) = chunk["choices"].get(0) else {
            return out;
        };
        let delta = &choice["delta"];

        if let Some(text) = delta["content"].as_str().filter(|s| !s.is_empty()) {
            let idx = match self.text_idx {
                Some(i) => i,
                None => {
                    let i = self.next_idx;
                    self.next_idx += 1;
                    self.text_idx = Some(i);
                    out.push((
                        "content_block_start",
                        json!({"type": "content_block_start", "index": i,
                               "content_block": {"type": "text", "text": ""}}),
                    ));
                    i
                }
            };
            out.push((
                "content_block_delta",
                json!({"type": "content_block_delta", "index": idx,
                       "delta": {"type": "text_delta", "text": text}}),
            ));
        }

        if let Some(tcs) = delta["tool_calls"].as_array() {
            for tc in tcs {
                let key = tc["index"].as_u64().unwrap_or(0);
                let args = tc["function"]["arguments"].as_str().unwrap_or("").to_string();

                let ready = {
                    let st = self.tools.entry(key).or_default();
                    if let Some(id) = tc["id"].as_str().filter(|s| !s.is_empty()) {
                        st.id = Some(id.to_string());
                    }
                    if let Some(n) = tc["function"]["name"].as_str().filter(|s| !s.is_empty()) {
                        st.name = Some(n.to_string());
                    }
                    st.idx.is_none() && st.id.is_some() && st.name.is_some()
                };

                if ready {
                    // Close the open text block before starting a tool block.
                    if let Some(ti) = self.text_idx.take() {
                        out.push(("content_block_stop", json!({"type": "content_block_stop", "index": ti})));
                    }
                    let idx = self.next_idx;
                    self.next_idx += 1;
                    let st = self.tools.get_mut(&key).expect("tool state exists");
                    st.idx = Some(idx);
                    out.push((
                        "content_block_start",
                        json!({"type": "content_block_start", "index": idx,
                               "content_block": {
                                   "type": "tool_use",
                                   "id": st.id.clone().unwrap_or_default(),
                                   "name": st.name.clone().unwrap_or_default(),
                                   "input": {},
                               }}),
                    ));
                    if !st.pending.is_empty() {
                        let pending = std::mem::take(&mut st.pending);
                        out.push((
                            "content_block_delta",
                            json!({"type": "content_block_delta", "index": idx,
                                   "delta": {"type": "input_json_delta", "partial_json": pending}}),
                        ));
                    }
                }

                if !args.is_empty() {
                    let st = self.tools.get_mut(&key).expect("tool state exists");
                    match st.idx {
                        Some(idx) => out.push((
                            "content_block_delta",
                            json!({"type": "content_block_delta", "index": idx,
                                   "delta": {"type": "input_json_delta", "partial_json": args}}),
                        )),
                        None => st.pending.push_str(&args),
                    }
                }
            }
        }

        if let Some(fr) = choice["finish_reason"].as_str() {
            self.stop = map_finish(fr);
        }
        out
    }

    /// Call once at upstream end (`[DONE]` or EOF).
    pub fn finish(&mut self) -> Vec<Ev> {
        let mut out: Vec<Ev> = Vec::new();
        if let Some(ti) = self.text_idx.take() {
            out.push(("content_block_stop", json!({"type": "content_block_stop", "index": ti})));
        }
        if self.next_idx == 0 {
            // Nothing produced: emit an empty text block so the message is valid.
            out.push(("content_block_start", json!({"type": "content_block_start", "index": 0,
                      "content_block": {"type": "text", "text": ""}})));
            out.push(("content_block_stop", json!({"type": "content_block_stop", "index": 0})));
        }
        for st in self.tools.values() {
            if let Some(idx) = st.idx {
                out.push(("content_block_stop", json!({"type": "content_block_stop", "index": idx})));
            }
        }
        out.push((
            "message_delta",
            json!({"type": "message_delta",
                   "delta": {"stop_reason": self.stop, "stop_sequence": null},
                   "usage": {"input_tokens": self.input_tokens, "output_tokens": self.output_tokens}}),
        ));
        out.push(("message_stop", json!({"type": "message_stop"})));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config {
            openai_api_key: "sk-test".into(),
            ..Config::default()
        }
    }

    #[test]
    fn maps_models() {
        let c = cfg();
        assert_eq!(map_model(&c, "claude-3-5-haiku-latest"), "gpt-4o-mini");
        assert_eq!(map_model(&c, "claude-sonnet-4"), "gpt-4o");
        assert_eq!(map_model(&c, "gpt-4.1"), "gpt-4.1");
    }

    #[test]
    fn converts_tool_round_trip() {
        let body = json!({
            "model": "claude-sonnet-4",
            "max_tokens": 50,
            "system": [{"type": "text", "text": "be brief"}],
            "messages": [
                {"role": "user", "content": "weather?"},
                {"role": "assistant", "content": [
                    {"type": "text", "text": "checking"},
                    {"type": "tool_use", "id": "t1", "name": "wx", "input": {"city": "KL"}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "t1", "content": "sunny"}
                ]}
            ],
            "tools": [{"name": "wx", "input_schema": {"type": "object"}}],
            "tool_choice": {"type": "any"}
        });
        let req = claude_to_openai(&body, &cfg()).unwrap();
        let msgs = req["messages"].as_array().unwrap();
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(msgs[2]["tool_calls"][0]["id"], "t1");
        assert_eq!(msgs[3]["role"], "tool");
        assert_eq!(msgs[3]["content"], "sunny");
        assert_eq!(req["tool_choice"], "required");
        assert_eq!(req["max_tokens"], 50u64.max(100).min(4096));
    }

    #[test]
    fn non_stream_response() {
        let resp = json!({
            "id": "x", "choices": [{"message": {"content": null, "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "wx", "arguments": "{\"a\":1}"}}
            ]}, "finish_reason": "tool_calls"}],
            "usage": {"prompt_tokens": 3, "completion_tokens": 4}
        });
        let out = openai_to_claude(&resp, "claude-sonnet-4");
        assert_eq!(out["stop_reason"], "tool_use");
        assert_eq!(out["content"][0]["input"]["a"], 1);
        assert_eq!(out["usage"]["output_tokens"], 4);
    }

    #[test]
    fn stream_text_then_tool() {
        let mut c = StreamConv::new("claude-sonnet-4".into());
        let mut names: Vec<&str> = c.start().iter().map(|e| e.0).collect();
        let chunks = [
            json!({"choices": [{"delta": {"content": "hi"}}]}),
            json!({"choices": [{"delta": {"tool_calls": [
                {"index": 0, "id": "c1", "function": {"name": "wx", "arguments": "{\"a\""}}
            ]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [
                {"index": 0, "function": {"arguments": ":1}"}}
            ]}, "finish_reason": "tool_calls"}]}),
        ];
        for ch in &chunks {
            names.extend(c.chunk(ch).iter().map(|e| e.0));
        }
        names.extend(c.finish().iter().map(|e| e.0));
        assert_eq!(
            names,
            vec![
                "message_start", "ping",
                "content_block_start", "content_block_delta", // text
                "content_block_stop",                          // text closed by tool
                "content_block_start", "content_block_delta", "content_block_delta", // tool
                "content_block_stop",                          // tool
                "message_delta", "message_stop",
            ]
        );
    }
}
