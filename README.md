# ProxyOpenAIApp

A macOS app that runs a local proxy. It lets [Claude Code](https://docs.anthropic.com/en/docs/claude-code) (and any client that speaks the Anthropic Messages API) talk to OpenAI-compatible providers such as **OpenAI** and **OpenRouter**.

Claude Code sends requests in Anthropic's format. The proxy converts them to OpenAI chat-completions format, forwards them to the provider, and converts the reply back, including streaming and tool calls.

```
Claude Code ──(Anthropic API)──▶ 127.0.0.1:8082 ProxyOpenAIApp ──(OpenAI API)──▶ OpenAI / OpenRouter
```

## Features

- Native macOS app: Dock icon, menu bar item, and settings window.
- Provider dropdown: **OpenAI** or **OpenRouter**. Selecting one fills in its base URL.
- Model mapping: Claude model names (haiku / sonnet / opus) map to the models you choose.
- Streaming responses (SSE) and tool calling.
- Optional client key check (`x-api-key` / `Bearer`) for the local proxy.
- Config stored locally with restricted permissions (0600).

## Requirements

- macOS 11 or later
- [Rust toolchain](https://rustup.rs) (for building)
- An API key from OpenAI or OpenRouter

## Build and install

```bash
git clone <this repo> ProxyOpenAIApp
cd ProxyOpenAIApp
./scripts/bundle.sh
```

`scripts/bundle.sh` builds a release binary, creates `ProxyOpenAIApp.app` with the icon, and ad-hoc signs it.

Run it:

```bash
open ProxyOpenAIApp.app
```

To move it into Applications, drag `ProxyOpenAIApp.app` there.

Because the build is ad-hoc signed and not notarized, macOS may block the first launch. Right-click the app and choose **Open**, or run:

```bash
xattr -dr com.apple.quarantine ProxyOpenAIApp.app
```

## Usage

### 1. Configure the provider

The settings window opens on launch. Fill in:

| Field | Description |
| --- | --- |
| **Provider** | `OpenAI` or `OpenRouter`. Fills the base URL. |
| **API key** | Your OpenAI or OpenRouter key. |
| **Base URL** | Pre-filled from the provider. Edit only for a custom endpoint. |
| **Proxy client key** | Optional. If set, clients must send this key to the proxy. |
| **Port** | Local port. Default `8082`. |
| **Big / Middle / Small model** | Models used for Claude opus / sonnet / haiku requests. |
| **Max / Min tokens limit** | Clamp for `max_tokens` sent upstream. |
| **Upstream timeout** | Seconds to wait for the provider. |

Click **Save settings**. If the proxy is running, it restarts with the new settings.

Example for OpenRouter:

- Provider: `OpenRouter`
- Big / Middle / Small: `nvidia/nemotron-3-ultra-550b-a55b:free` (or any tool-capable model ID from openrouter.ai/models)

Example for OpenAI:

- Provider: `OpenAI`
- Big: `gpt-4o`, Middle: `gpt-4o`, Small: `gpt-4o-mini`

### 2. Start the proxy

Click **Start proxy** in the window, or choose **Start proxy** from the menu bar item. The status line shows `Running on 127.0.0.1:8082`.

### 3. Point Claude Code at the proxy

In the window, click **Copy env export**, or run in a terminal:

```bash
export ANTHROPIC_BASE_URL=http://127.0.0.1:8082
# only if you set a Proxy client key:
export ANTHROPIC_API_KEY=<your proxy client key>
```

Then start Claude Code as usual:

```bash
claude
```

### 4. Menu bar and window

- **Menu bar item** (`Proxy: on` / `Proxy: off`): show the settings window, start/stop, copy the env export, open the config file, quit.
- **Closing the window** hides it. The proxy keeps running. Reopen it from the menu bar: **Show settings window**.
- **Quit** from the menu bar item stops the proxy and exits.

### Health check

```bash
curl http://127.0.0.1:8082/health
```

## API endpoints

| Method | Path | Purpose |
| --- | --- | --- |
| POST | `/v1/messages` | Messages API, streaming and non-streaming |
| POST | `/v1/messages/count_tokens` | Rough token estimate (≈ 4 characters per token) |
| GET | `/health` | Status and configuration check |
| GET | `/` | Basic info |

## Configuration file

Settings are saved to:

```
~/Library/Application Support/ProxyOpenAIApp/config.json   # non-secret settings
~/Library/Application Support/ProxyOpenAIApp/.env          # secrets (0600)
```

Secrets never go into `config.json`. The `.env` file holds:

```bash
OPENAI_API_KEY=your-api-key-here
PROXY_API_KEY=            # optional client key for the local proxy
```

Process environment variables with the same names override `.env`. A template is in `.env.example`. Keys left in an older `config.json` are moved to `.env` automatically on first launch.

Example `config.json`:

```json
{
  "provider": "openrouter",
  "openai_base_url": "https://openrouter.ai/api/v1",
  "port": 8082,
  "big_model": "nvidia/nemotron-3-ultra-550b-a55b:free",
  "middle_model": "nvidia/nemotron-3-ultra-550b-a55b:free",
  "small_model": "nvidia/nemotron-3-ultra-550b-a55b:free",
  "max_tokens_limit": 4096,
  "min_tokens_limit": 100,
  "request_timeout_secs": 90
}
```

Use **Open config file** in the window or menu bar to edit it directly. Restart the proxy after editing.

## Model mapping

Claude Code sends Claude model names. The proxy maps them as follows:

- names containing `haiku` → **Small model**
- names containing `sonnet` → **Middle model**
- anything else (including `opus`) → **Big model**

Model names that already look like OpenAI model IDs (`gpt-…`, `o1-…`, `deepseek-…`, `doubao-…`, `ep-…`) pass through unchanged.

## Limitations

- Only the Messages API surface Claude Code uses is implemented. Not a full Anthropic API replacement.
- Reasoning-model `reasoning_details` are not carried between turns, because the Messages format has no equivalent field.
- No Azure OpenAI or custom upstream headers.
- The API key is stored in plain JSON (file permissions 0600), not in the Keychain.
- The app does not start at login.
- The app is not notarized. See the first-launch note above.

## Troubleshooting

- **Menu bar item not visible:** the menu bar may be full or hidden behind the notch. Quit some other menu bar apps, or use the settings window instead.
- **"Port unavailable":** another process uses the port. Change **Port** and save.
- **"Set the OpenAI API key":** enter the key in the settings window and save.
- **401 from the proxy:** the client key doesn't match **Proxy client key**. Set `ANTHROPIC_API_KEY` to the same value, or clear the field.
- **Upstream error:** the provider's message is returned in the Claude response. Check the model ID and that the model supports tool calling.
- **Timeouts:** raise **Upstream timeout**.

## Development

```bash
cargo build      # debug build
cargo test       # unit tests for conversion logic
./scripts/bundle.sh   # release .app bundle
```

Source layout:

- `src/main.rs`: app, tray, window, event loop
- `src/ui.rs`: settings page (HTML/JS)
- `src/server.rs`: HTTP server (axum)
- `src/convert.rs`: Anthropic ↔ OpenAI request/response/stream conversion
- `src/config.rs`: config load/save/validate

## Credits

Conversion logic is ported from the Python project `claude-code-proxy`.
