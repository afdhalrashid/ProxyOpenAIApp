//! Settings window HTML. Talks to Rust via `window.ipc.postMessage(json)`;
//! Rust pushes state via `window.render(state)`.

pub const HTML: &str = r##"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<style>
  body { font: 13px -apple-system, system-ui, sans-serif; margin: 0; padding: 16px;
         background: #f5f5f7; color: #1d1d1f; }
  h1 { font-size: 16px; margin: 0; }
  .sub { color: #666; margin: 2px 0 12px; }
  .card { background: #fff; border-radius: 10px; padding: 12px 14px; margin-bottom: 12px;
          box-shadow: 0 1px 2px rgba(0,0,0,.08); }
  .row { display: flex; align-items: center; gap: 8px; margin: 6px 0; }
  label { width: 176px; color: #333; flex-shrink: 0; }
  input { flex: 1; min-width: 0; padding: 5px 7px; border: 1px solid #ccc; border-radius: 6px; font: inherit; }
  .btns { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 8px; }
  button { padding: 6px 12px; border-radius: 6px; border: 1px solid #bbb; background: #fff; font: inherit; cursor: pointer; }
  button.primary { background: #0a7aff; color: #fff; border-color: #0a7aff; }
  button.danger { background: #ff3b30; color: #fff; border-color: #ff3b30; }
  #status { font-weight: 600; font-size: 14px; }
  #msg { color: #0a7aff; min-height: 16px; margin-top: 8px; }
  .hint { color: #666; font-size: 12px; margin-top: 8px; }
  code { background: #eee; padding: 1px 4px; border-radius: 4px; }
  @media (prefers-color-scheme: dark) {
    body { background: #1e1e1e; color: #eee; }
    .card { background: #2a2a2c; }
    input { background: #1e1e1e; color: #eee; border-color: #555; }
    label { color: #ccc; }
    button { background: #333; color: #eee; border-color: #555; }
    .sub, .hint { color: #aaa; }
    code { background: #333; }
  }
</style>
</head>
<body>
<h1>ProxyOpenAIApp</h1>
<div class="sub">Claude Code → OpenAI-compatible proxy</div>

<div class="card">
  <div id="status">…</div>
  <div class="btns">
    <button id="toggle" class="primary">Start proxy</button>
    <button id="copy">Copy env export</button>
    <button id="openCfg">Open config file</button>
  </div>
  <div id="msg"></div>
</div>

<div class="card">
  <div class="row"><label>Provider</label>
    <select id="provider">
      <option value="openai">OpenAI</option>
      <option value="openrouter">OpenRouter</option>
    </select></div>
  <div class="row"><label>OpenAI API key</label><input id="openai_api_key" type="password" autocomplete="off"></div>
  <div class="row"><label>Base URL</label><input id="openai_base_url"></div>
  <div class="row"><label>Proxy client key (optional)</label><input id="anthropic_api_key" type="password" autocomplete="off"></div>
  <div class="row"><label>Port</label><input id="port" type="number" min="1" max="65535"></div>
  <div class="row"><label>Big model (opus)</label><input id="big_model"></div>
  <div class="row"><label>Middle model (sonnet)</label><input id="middle_model"></div>
  <div class="row"><label>Small model (haiku)</label><input id="small_model"></div>
  <div class="row"><label>Max tokens limit</label><input id="max_tokens_limit" type="number" min="1"></div>
  <div class="row"><label>Min tokens limit</label><input id="min_tokens_limit" type="number" min="1"></div>
  <div class="row"><label>Upstream timeout (s)</label><input id="request_timeout_secs" type="number" min="1"></div>
  <div class="btns"><button id="save" class="primary">Save settings</button></div>
  <div class="hint">Saving restarts the proxy if it is running.<br>
    Claude Code: <code>export ANTHROPIC_BASE_URL=http://127.0.0.1:PORT</code></div>
</div>

<script>
  const PRESETS = { openai: "https://api.openai.com/v1", openrouter: "https://openrouter.ai/api/v1" };
  const FIELDS = ["provider", "openai_api_key", "openai_base_url", "anthropic_api_key", "port",
                  "big_model", "middle_model", "small_model",
                  "max_tokens_limit", "min_tokens_limit", "request_timeout_secs"];
  const NUMERIC = ["port", "max_tokens_limit", "min_tokens_limit", "request_timeout_secs"];

  function send(cmd, extra) {
    window.ipc.postMessage(JSON.stringify(Object.assign({ cmd: cmd }, extra || {})));
  }

  function collect() {
    const c = {};
    for (const f of FIELDS) {
      const v = document.getElementById(f).value;
      c[f] = NUMERIC.includes(f) ? Number(v) : v.trim();
    }
    return c;
  }

  window.render = function (s) {
    document.getElementById("status").textContent = s.status;
    const t = document.getElementById("toggle");
    t.textContent = s.running ? "Stop proxy" : "Start proxy";
    t.className = s.running ? "danger" : "primary";
    document.getElementById("msg").textContent = s.note || "";
    if (s.fill) {
      for (const f of FIELDS) {
        const v = s.config[f];
        document.getElementById(f).value = v === undefined || v === null ? "" : v;
      }
    }
  };

  document.getElementById("provider").onchange = (e) => {
    // Switch the base URL to the preset, unless the user typed a custom URL.
    const url = document.getElementById("openai_base_url");
    const current = url.value.trim();
    if (current === "" || Object.values(PRESETS).includes(current)) {
      url.value = PRESETS[e.target.value];
    }
  };
  document.getElementById("toggle").onclick = () => send("toggle");
  document.getElementById("copy").onclick = () => send("copy");
  document.getElementById("openCfg").onclick = () => send("open_config");
  document.getElementById("save").onclick = () => send("save", { config: collect() });

  send("ready");
</script>
</body>
</html>
"##;
