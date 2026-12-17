//! Main window HTML. Layout and palette follow the Copilot Proxy desktop app
//! (sidebar + Overview / Agents / Models / Activity / Settings pages).
//! Talks to Rust via `window.ipc.postMessage(json)`; Rust pushes state via
//! `window.render(state)` and activity rows via `window.renderActivity(rows)`.

pub const HTML: &str = r##"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  :root {
    --canvas: #F8F9FB; --sidebar: #F2F4F7; --surface: #FFFFFF; --well: #F3F5F8;
    --hover: #E9EDF3; --border: #E5E8EE; --border-strong: #D2D8E2;
    --text: #111318; --muted: #5B6472; --faint: #848E9C;
    --accent: #2563EB; --accent-hover: #1D4ED8; --accent-soft: #EFF4FF; --accent-border: #C7D8FE;
    --success: #15803D; --success-dot: #22C55E; --success-soft: #ECFDF3; --success-border: #BBF7D0;
    --warning: #B45309; --warning-soft: #FEF9EC; --warning-border: #FDE68A;
    --error: #DC2626; --error-soft: #FEF2F2; --error-border: #FECACA;
    --shadow: rgba(15, 23, 42, 0.06);
  }
  html[data-theme="dark"] {
    --canvas: #0D0F14; --sidebar: #11141B; --surface: #161A22; --well: #10131A;
    --hover: #1F2531; --border: #222836; --border-strong: #31394B;
    --text: #F3F4F6; --muted: #98A2B3; --faint: #6B7280;
    --accent: #4C8DFF; --accent-hover: #69A1FF; --accent-soft: #152238; --accent-border: #274270;
    --success: #34D399; --success-dot: #34D399; --success-soft: #0E2920; --success-border: #1A4939;
    --warning: #FBBF24; --warning-soft: #281F10; --warning-border: #4A3A1B;
    --error: #F87171; --error-soft: #2B1618; --error-border: #52252A;
    --shadow: rgba(0, 0, 0, 0.38);
  }
  @media (prefers-color-scheme: dark) {
    html:not([data-theme="light"]) {
      --canvas: #0D0F14; --sidebar: #11141B; --surface: #161A22; --well: #10131A;
      --hover: #1F2531; --border: #222836; --border-strong: #31394B;
      --text: #F3F4F6; --muted: #98A2B3; --faint: #6B7280;
      --accent: #4C8DFF; --accent-hover: #69A1FF; --accent-soft: #152238; --accent-border: #274270;
      --success: #34D399; --success-dot: #34D399; --success-soft: #0E2920; --success-border: #1A4939;
      --warning: #FBBF24; --warning-soft: #281F10; --warning-border: #4A3A1B;
      --error: #F87171; --error-soft: #2B1618; --error-border: #52252A;
      --shadow: rgba(0, 0, 0, 0.38);
    }
  }

  * { box-sizing: border-box; }
  html, body { height: 100%; margin: 0; }
  body {
    font: 13px -apple-system, BlinkMacSystemFont, "SF Pro Text", system-ui, sans-serif;
    background: var(--canvas); color: var(--text);
    display: flex; overflow: hidden; -webkit-font-smoothing: antialiased;
  }

  /* Sidebar */
  .sidebar {
    width: 216px; flex-shrink: 0; height: 100%; display: flex; flex-direction: column;
    background: var(--sidebar); border-right: 1px solid var(--border);
  }
  .brand { padding: 42px 16px 18px; display: flex; gap: 10px; align-items: center; }
  .brand-mark {
    width: 34px; height: 34px; border-radius: 9px; display: grid; place-items: center;
    background: var(--surface); border: 1px solid var(--border); box-shadow: 0 1px 2px var(--shadow);
  }
  .brand-mark svg { width: 20px; height: 20px; color: var(--accent); }
  .brand-name { font-size: 13.5px; font-weight: 600; }
  .brand-sub { font-size: 11px; color: var(--muted); margin-top: 2px; }
  .nav { padding: 0 10px; display: flex; flex-direction: column; gap: 4px; }
  .nav button {
    display: flex; align-items: center; gap: 10px; width: 100%; padding: 9px 12px;
    border: 0; border-radius: 8px; background: transparent; color: var(--text);
    font: inherit; font-size: 13px; cursor: pointer; text-align: left;
  }
  .nav button:hover { background: var(--hover); }
  .nav button.active { background: var(--surface); box-shadow: 0 1px 2px var(--shadow); font-weight: 500; }
  .nav button.active .ic { color: var(--accent); }
  .nav .ic { width: 16px; height: 16px; color: var(--muted); flex-shrink: 0; }
  .nav .count { margin-left: auto; font-size: 11px; color: var(--faint); }
  .spacer { flex: 1; }
  .gateway {
    display: flex; align-items: center; gap: 6px; padding: 10px 14px;
    border-top: 1px solid var(--border); font-size: 12px;
  }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--faint); flex-shrink: 0; }
  .dot.on { background: var(--success-dot); }
  .gateway .host { margin-left: auto; font-family: ui-monospace, Menlo, monospace; font-size: 11px; color: var(--faint); }
  .version { padding: 0 14px 12px; font-size: 10.5px; color: var(--faint); }

  /* Main */
  main { flex: 1; min-width: 0; height: 100%; overflow-y: auto; padding: 42px 28px 28px; }
  .page { display: none; max-width: 760px; }
  .page.active { display: block; }
  h1 { font-size: 20px; font-weight: 600; margin: 0 0 4px; }
  .lead { color: var(--muted); margin: 0 0 20px; font-size: 13px; }
  .card {
    background: var(--surface); border: 1px solid var(--border); border-radius: 12px;
    padding: 16px; margin-bottom: 14px; box-shadow: 0 1px 2px var(--shadow);
  }
  .card-title { font-size: 13px; font-weight: 600; margin: 0 0 10px; }
  .card-sub { color: var(--muted); font-size: 12px; margin: -4px 0 12px; }
  .status-row { display: flex; align-items: center; gap: 12px; }
  .pill {
    display: inline-flex; align-items: center; gap: 6px; padding: 3px 9px; border-radius: 999px;
    font-size: 12px; font-weight: 500; background: var(--well); color: var(--muted);
    border: 1px solid var(--border);
  }
  .pill.on { background: var(--success-soft); color: var(--success); border-color: var(--success-border); }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .metric { background: var(--well); border: 1px solid var(--border); border-radius: 10px; padding: 12px; }
  .metric .k { font-size: 11px; color: var(--muted); margin-bottom: 4px; }
  .metric .v { font-size: 13.5px; font-weight: 500; word-break: break-all; }
  .mono { font-family: ui-monospace, Menlo, monospace; font-size: 12px; }
  .codebox {
    background: var(--well); border: 1px solid var(--border); border-radius: 8px;
    padding: 10px 12px; font-family: ui-monospace, Menlo, monospace; font-size: 12px;
    white-space: pre-wrap; word-break: break-all; margin: 0 0 10px;
  }
  .btns { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 12px; }
  button.btn {
    padding: 7px 13px; border-radius: 8px; border: 1px solid var(--border-strong);
    background: var(--surface); color: var(--text); font: inherit; cursor: pointer;
  }
  button.btn:hover { background: var(--hover); }
  button.btn.primary { background: var(--accent); color: #fff; border-color: var(--accent); }
  button.btn.primary:hover { background: var(--accent-hover); }
  button.btn.danger { background: var(--error); color: #fff; border-color: var(--error); }
  .note {
    display: none; padding: 9px 12px; border-radius: 8px; margin-bottom: 14px;
    background: var(--accent-soft); border: 1px solid var(--accent-border); color: var(--accent); font-size: 12.5px;
  }
  .note.show { display: block; }
  .note.error { background: var(--error-soft); border-color: var(--error-border); color: var(--error); }

  table { width: 100%; border-collapse: collapse; font-size: 12.5px; }
  th, td { text-align: left; padding: 9px 10px; border-bottom: 1px solid var(--border); }
  th { color: var(--muted); font-weight: 500; font-size: 11.5px; }
  td.mono { font-size: 11.5px; }
  .ok { color: var(--success); }
  .bad { color: var(--error); }
  .empty { color: var(--muted); text-align: center; padding: 22px 10px; }

  .row { display: flex; align-items: center; gap: 10px; margin: 8px 0; }
  .row label { width: 190px; color: var(--muted); flex-shrink: 0; font-size: 12.5px; }
  input, select {
    flex: 1; min-width: 0; padding: 7px 9px; border: 1px solid var(--border-strong); border-radius: 8px;
    background: var(--well); color: var(--text); font: inherit;
  }
  input:focus, select:focus { outline: 2px solid var(--accent-border); border-color: var(--accent); }
  .hint { color: var(--faint); font-size: 12px; margin-top: 10px; line-height: 1.5; }
  code { font-family: ui-monospace, Menlo, monospace; background: var(--well); padding: 1px 5px; border-radius: 4px; }
</style>
</head>
<body>

<aside class="sidebar">
  <div class="brand">
    <div class="brand-mark">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h7M4 17h7M13 7l7 5-7 5"/></svg>
    </div>
    <div>
      <div class="brand-name">ProxyOpenAIApp</div>
      <div class="brand-sub" id="brandSub">Stopped</div>
    </div>
  </div>

  <nav class="nav" id="nav">
    <button data-page="overview"><span class="ic" data-icon="overview"></span><span>Overview</span></button>
    <button data-page="agents"><span class="ic" data-icon="agents"></span><span>Agents</span></button>
    <button data-page="models"><span class="ic" data-icon="models"></span><span>Models</span></button>
    <button data-page="activity"><span class="ic" data-icon="activity"></span><span>Activity</span></button>
    <button data-page="settings"><span class="ic" data-icon="settings"></span><span>Settings</span></button>
  </nav>

  <div class="spacer"></div>
  <div class="gateway">
    <span class="dot" id="gwDot"></span>
    <span id="gwLabel">Stopped</span>
    <span class="host" id="gwHost"></span>
  </div>
  <div class="version">v0.1.0 · Native Rust</div>
</aside>

<main>
  <div class="note" id="note"></div>

  <!-- Overview -->
  <section class="page" id="page-overview">
    <h1>Overview</h1>
    <p class="lead">Local proxy that lets Claude Code talk to OpenAI-compatible providers.</p>
    <div class="card">
      <div class="status-row">
        <span class="pill" id="ovPill"><span class="dot"></span><span id="ovStatus">Stopped</span></span>
        <span style="flex:1"></span>
        <button class="btn primary" id="toggle">Start proxy</button>
      </div>
    </div>
    <div class="card">
      <div class="card-title">Claude settings</div>
      <div class="btns" style="margin-top:0"><button class="btn" id="restoreBtn">Restore original settings</button></div>
      <div class="codebox" id="restoreResult" style="display:none; margin-top:12px; white-space:normal"></div>
    </div>

    <div class="card">
      <div class="card-title">Connection test</div>
      <div class="card-sub">Sends one short request to the middle model (<span class="mono" id="testModel">—</span>) to confirm the API key, base URL, and model name work.</div>
      <div class="btns" style="margin-top:0"><button class="btn" id="testBtn">Test connection</button></div>
      <div class="codebox" id="testResult" style="display:none; margin-top:12px; white-space:normal"></div>
    </div>
    <div class="card">
      <div class="card-title">Gateway</div>
      <div class="grid">
        <div class="metric"><div class="k">Endpoint</div><div class="v mono" id="ovEndpoint">—</div></div>
        <div class="metric"><div class="k">Provider</div><div class="v" id="ovProvider">—</div></div>
        <div class="metric"><div class="k">Upstream base URL</div><div class="v mono" id="ovBase">—</div></div>
        <div class="metric"><div class="k">Client key</div><div class="v" id="ovKey">—</div></div>
      </div>
    </div>
  </section>

  <!-- Agents -->
  <section class="page" id="page-agents">
    <h1>Agents</h1>
    <p class="lead">Point Claude Code at this gateway.</p>
    <div class="card">
      <div class="card-title">Claude Code</div>
      <div class="card-sub">Paste in your terminal, then run <code>claude</code>.</div>
      <pre class="codebox" id="envSnippet">export ANTHROPIC_BASE_URL=http://127.0.0.1:8082</pre>
      <div class="btns"><button class="btn primary" id="copy">Copy env export</button></div>
    </div>
    <div class="card">
      <div class="card-title">Test request</div>
      <div class="card-sub">Quick check that the gateway answers.</div>
      <pre class="codebox" id="curlSnippet">curl http://127.0.0.1:8082/health</pre>
    </div>
  </section>

  <!-- Models -->
  <section class="page" id="page-models">
    <h1>Models</h1>
    <p class="lead">Claude model families and the upstream model each one maps to.</p>
    <div class="card" style="padding:0; overflow:hidden">
      <table>
        <thead><tr><th>Claude family</th><th>Matches</th><th>Upstream model</th></tr></thead>
        <tbody id="modelRows"></tbody>
      </table>
    </div>
    <div class="hint">Names that already look like OpenAI model IDs (<code>gpt-…</code>, <code>o1-…</code>) pass through unchanged.</div>
  </section>

  <!-- Activity -->
  <section class="page" id="page-activity">
    <h1>Activity</h1>
    <p class="lead">Session activity stores request metadata only. Prompts and responses are never saved.</p>
    <div class="card" style="padding:0; overflow:hidden">
      <table>
        <thead><tr><th>Time</th><th>Model</th><th>Endpoint</th><th>Status</th><th>Duration</th><th>Stream</th></tr></thead>
        <tbody id="activityRows"><tr><td class="empty" colspan="6">No requests yet</td></tr></tbody>
      </table>
    </div>
  </section>

  <!-- Settings -->
  <section class="page" id="page-settings">
    <h1>Settings</h1>
    <p class="lead">Appearance, gateway preferences, and upstream provider.</p>
    <div class="card">
      <div class="card-title">Appearance</div>
      <div class="row"><label>Theme</label>
        <select id="theme">
          <option value="system">System</option>
          <option value="light">Light</option>
          <option value="dark">Dark</option>
        </select></div>
    </div>
    <div class="card">
      <div class="card-title">Upstream</div>
      <div class="row"><label>Provider</label>
        <select id="provider">
          <option value="openai">OpenAI</option>
          <option value="openrouter">OpenRouter</option>
        </select></div>
      <div class="row"><label>API key</label><input id="openai_api_key" type="password" autocomplete="off"></div>
      <div class="row"><label>Base URL</label><input id="openai_base_url"></div>
    </div>
    <div class="card">
      <div class="card-title">Gateway</div>
      <div class="row"><label>Proxy client key (optional)</label><input id="anthropic_api_key" type="password" autocomplete="off"></div>
      <div class="row"><label>Port</label><input id="port" type="number" min="1" max="65535"></div>
      <div class="row"><label>Big model (opus)</label><input id="big_model"></div>
      <div class="row"><label>Middle model (sonnet)</label><input id="middle_model"></div>
      <div class="row"><label>Small model (haiku)</label><input id="small_model"></div>
      <div class="row"><label>Max tokens limit</label><input id="max_tokens_limit" type="number" min="1"></div>
      <div class="row"><label>Min tokens limit</label><input id="min_tokens_limit" type="number" min="1"></div>
      <div class="row"><label>Upstream timeout (s)</label><input id="request_timeout_secs" type="number" min="1"></div>
      <div class="btns">
        <button class="btn primary" id="save">Save settings</button>
        <button class="btn" id="openCfg">Open config file</button>
      </div>
      <div class="hint">Saving restarts the proxy if it is running. Secrets are stored in <code>.env</code>, not <code>config.json</code>.</div>
    </div>
  </section>
</main>

<script>
  const ICONS = {
    overview: '<rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/>',
    agents: '<path d="M4 17l6-6-6-6"/><path d="M12 19h8"/>',
    models: '<path d="M12 2l9 5v10l-9 5-9-5V7z"/><path d="M12 22V12M3 7l9 5 9-5"/>',
    activity: '<path d="M3 12h4l3-8 4 16 3-8h4"/>',
    settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>'
  };
  document.querySelectorAll("[data-icon]").forEach((el) => {
    el.innerHTML = '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">' + ICONS[el.dataset.icon] + "</svg>";
  });

  const PRESETS = { openai: "https://api.openai.com/v1", openrouter: "https://openrouter.ai/api/v1" };
  const FIELDS = ["provider", "openai_api_key", "openai_base_url", "anthropic_api_key", "port",
                  "big_model", "middle_model", "small_model",
                  "max_tokens_limit", "min_tokens_limit", "request_timeout_secs"];
  const NUMERIC = ["port", "max_tokens_limit", "min_tokens_limit", "request_timeout_secs"];

  let state = { running: false, config: {} };
  let activityTimer = null;
  let noteTimer = null;

  function send(cmd, extra) {
    window.ipc.postMessage(JSON.stringify(Object.assign({ cmd: cmd }, extra || {})));
  }
  function $(id) { return document.getElementById(id); }

  function collect() {
    const c = {};
    for (const f of FIELDS) {
      const v = $(f).value;
      c[f] = NUMERIC.includes(f) ? Number(v) : v.trim();
    }
    return c;
  }

  function showNote(text, isError) {
    const n = $("note");
    n.textContent = text;
    n.className = "note show" + (isError ? " error" : "");
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => { n.className = "note"; }, 6000);
  }

  function showPage(name) {
    document.querySelectorAll(".page").forEach((p) => p.classList.toggle("active", p.id === "page-" + name));
    document.querySelectorAll(".nav button").forEach((b) => b.classList.toggle("active", b.dataset.page === name));
    clearInterval(activityTimer);
    activityTimer = null;
    if (name === "activity") {
      send("activity");
      activityTimer = setInterval(() => send("activity"), 3000);
    }
  }

  function endpoint(cfg) { return "http://127.0.0.1:" + (cfg.port || 8082); }

  function renderModels(cfg) {
    const rows = [
      ["Opus", "claude-*opus*", cfg.big_model],
      ["Sonnet", "claude-*sonnet*", cfg.middle_model],
      ["Haiku", "claude-*haiku*", cfg.small_model],
    ];
    $("modelRows").innerHTML = rows.map((r) =>
      "<tr><td>" + r[0] + "</td><td class=\"mono\">" + r[1] + "</td><td class=\"mono\">" + (r[2] || "—") + "</td></tr>"
    ).join("");
  }

  window.render = function (s) {
    state = s;
    const cfg = s.config || {};
    const running = !!s.running;
    const label = s.status || (running ? "Running" : "Stopped");

    $("brandSub").textContent = label;
    $("gwDot").className = "dot" + (running ? " on" : "");
    $("gwLabel").textContent = label;
    $("gwHost").textContent = running ? "127.0.0.1:" + cfg.port : "";

    $("ovPill").className = "pill" + (running ? " on" : "");
    $("ovStatus").textContent = running ? "Running" : "Stopped";
    $("ovEndpoint").textContent = endpoint(cfg);
    $("ovProvider").textContent = cfg.provider === "openrouter" ? "OpenRouter" : "OpenAI";
    $("ovBase").textContent = cfg.openai_base_url || "—";
    $("ovKey").textContent = cfg.anthropic_api_key ? "Required" : "Not required";

    const t = $("toggle");
    t.textContent = running ? "Stop proxy" : "Start proxy";
    t.className = "btn " + (running ? "danger" : "primary");

    $("testModel").textContent = cfg.middle_model || "—";
    $("envSnippet").textContent = "export ANTHROPIC_BASE_URL=" + endpoint(cfg);
    $("curlSnippet").textContent = "curl " + endpoint(cfg) + "/health";
    renderModels(cfg);

    if (s.note) showNote(s.note, s.note.startsWith("Error"));

    if (s.fill) {
      for (const f of FIELDS) {
        const v = cfg[f];
        $(f).value = v === undefined || v === null ? "" : v;
      }
    }
  };

  window.renderRestore = function (msg) {
    const box = $("restoreResult");
    box.style.display = "block";
    box.style.color = msg.startsWith("Restored") ? "var(--success)" : "var(--error)";
    box.textContent = msg;
    $("restoreBtn").disabled = false;
    $("restoreBtn").textContent = "Restore original settings";
  };

  window.renderTest = function (r) {
    const box = $("testResult");
    box.style.display = "block";
    box.style.color = r.ok ? "var(--success)" : "var(--error)";
    box.textContent = r.message;
    $("testBtn").disabled = false;
    $("testBtn").textContent = "Test connection";
  };

  window.renderActivity = function (rows) {
    const tbody = $("activityRows");
    if (!rows || rows.length === 0) {
      tbody.innerHTML = '<tr><td class="empty" colspan="6">No requests yet</td></tr>';
      return;
    }
    tbody.innerHTML = rows.map((r) => {
      const ok = r.status >= 200 && r.status < 300;
      const time = new Date(r.time * 1000).toLocaleTimeString();
      return "<tr><td>" + time + "</td><td class=\"mono\">" + (r.model || "—") + "</td><td class=\"mono\">" + r.endpoint +
        "</td><td class=\"" + (ok ? "ok" : "bad") + "\">" + r.status + "</td><td>" + r.duration_ms + " ms</td><td>" +
        (r.stream ? "Yes" : "No") + "</td></tr>";
    }).join("");
  };

  // Navigation
  document.querySelectorAll(".nav button").forEach((b) => {
    b.onclick = () => showPage(b.dataset.page);
  });

  // Provider preset: fill the base URL right away, unless the user typed a custom one.
  function applyProvider(provider) {
    const url = $("openai_base_url");
    const current = url.value.trim();
    if (current === "" || Object.values(PRESETS).includes(current)) {
      url.value = PRESETS[provider];
    }
    $("ovProvider").textContent = provider === "openrouter" ? "OpenRouter" : "OpenAI";
    $("ovBase").textContent = url.value.trim() || "—";
    showNote("Base URL: " + url.value.trim() + " — click Save settings to apply.", false);
  }
  $("provider").onchange = (e) => applyProvider(e.target.value);

  $("toggle").onclick = () => send("toggle");
  $("testBtn").onclick = () => {
    const box = $("testResult");
    box.style.display = "block";
    box.style.color = "var(--muted)";
    box.textContent = "Testing…";
    $("testBtn").disabled = true;
    $("testBtn").textContent = "Testing…";
    send("test");
  };
  $("restoreBtn").onclick = () => {
    const box = $("restoreResult");
    box.style.display = "block";
    box.style.color = "var(--muted)";
    box.textContent = "Restoring…";
    $("restoreBtn").disabled = true;
    $("restoreBtn").textContent = "Restoring…";
    send("restore_claude");
  };
  $("copy").onclick = () => send("copy");
  $("openCfg").onclick = () => send("open_config");
  $("save").onclick = () => send("save", { config: collect() });

  // Appearance. localStorage can be blocked in the webview; fall back to System.
  function applyTheme(pref) {
    if (pref === "system") document.documentElement.removeAttribute("data-theme");
    else document.documentElement.setAttribute("data-theme", pref);
  }
  function storedTheme() {
    try { return localStorage.getItem("theme") || "system"; } catch (e) { return "system"; }
  }
  function storeTheme(pref) {
    try { localStorage.setItem("theme", pref); } catch (e) { /* not persisted */ }
  }
  const savedTheme = storedTheme();
  $("theme").value = savedTheme;
  applyTheme(savedTheme);
  $("theme").onchange = (e) => {
    storeTheme(e.target.value);
    applyTheme(e.target.value);
  };

  showPage("overview");
  send("ready");
</script>
</body>
</html>
"##;
