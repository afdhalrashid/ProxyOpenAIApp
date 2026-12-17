//! Connection test: sends one small chat completion to the configured upstream
//! model, so the user can confirm the API key, base URL, and model name work.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::config::Config;

#[derive(Debug)]
pub struct ProbeResult {
    pub ok: bool,
    pub message: String,
}

/// Blocking probe. Run it on a worker thread, never on the UI thread.
pub fn run(cfg: &Config) -> ProbeResult {
    if cfg.openai_api_key.trim().is_empty() {
        return fail("Set the API key in Settings first");
    }
    let model = cfg.middle_model.trim();
    if model.is_empty() {
        return fail("Set the middle model in Settings first");
    }

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return fail(&format!("runtime error: {e}")),
    };
    rt.block_on(send(cfg, model))
}

async fn send(cfg: &Config, model: &str) -> ProbeResult {
    let client = match reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(e) => return fail(&format!("http client: {e}")),
    };
    let url = format!("{}/chat/completions", cfg.openai_base_url.trim_end_matches('/'));
    let body = json!({
        "model": model,
        "messages": [{"role": "user", "content": "Reply with the single word OK."}],
        "max_tokens": 16,
    });

    let started = Instant::now();
    let resp = match client
        .post(&url)
        .bearer_auth(cfg.openai_api_key.trim())
        .json(&body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return fail(&format!("Could not reach {url}: {e}")),
    };
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let ms = started.elapsed().as_millis();

    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(String::from))
            .unwrap_or_else(|| text.chars().take(300).collect());
        return fail(&format!("HTTP {}: {detail}", status.as_u16()));
    }

    let reply = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v["choices"][0]["message"]["content"].as_str().map(str::trim).map(String::from))
        .unwrap_or_default();
    ProbeResult {
        ok: true,
        message: format!("Connected · {model} · {ms} ms · reply: {reply}"),
    }
}

fn fail(msg: &str) -> ProbeResult {
    ProbeResult {
        ok: false,
        message: msg.to_string(),
    }
}
