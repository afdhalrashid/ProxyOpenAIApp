mod config;
mod convert;
mod server;
mod ui;

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS};
use tao::window::{Window, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use wry::{WebView, WebViewBuilder};

use config::Config;
mod claude_settings;
mod probe;

#[derive(Debug)]
pub enum UserEvent {
    /// JSON message posted from the settings page.
    Ipc(String),
    /// JavaScript to run in the settings webview (sent from worker threads).
    Eval(String),
}

const ID_SHOW: &str = "show";
const ID_TOGGLE: &str = "toggle";
const ID_COPY: &str = "copy";
const ID_CONFIG: &str = "config";
const ID_QUIT: &str = "quit";

/// Black menu-bar template icon: filled disc when running, ring when stopped.
fn make_icon(running: bool) -> Icon {
    let s: u32 = 44;
    let c = s as f32 / 2.0;
    let mut rgba = vec![0u8; (s * s * 4) as usize];
    for y in 0..s {
        for x in 0..s {
            let dx = x as f32 + 0.5 - c;
            let dy = y as f32 + 0.5 - c;
            let d = (dx * dx + dy * dy).sqrt();
            let on = if running {
                d <= 17.0
            } else {
                (12.0..=17.0).contains(&d)
            };
            if on {
                let i = ((y * s + x) * 4) as usize;
                rgba[i + 3] = 255;
            }
        }
    }
    Icon::from_rgba(rgba, s, s).expect("valid icon buffer")
}

struct App {
    window: Window,
    webview: WebView,
    tray: Option<TrayIcon>,
    status: MenuItem,
    toggle: MenuItem,
    /// Shutdown handle for the running server, if any.
    running: Option<tokio::sync::oneshot::Sender<()>>,
    /// Port of the currently running server.
    port: Option<u16>,
    /// Info or error message shown in window and tray.
    note: Option<String>,
    /// Lets worker threads push JS back to the webview.
    proxy: EventLoopProxy<UserEvent>,
}

impl App {
    fn is_running(&self) -> bool {
        self.running.is_some()
    }

    fn start(&mut self) {
        self.note = None;
        let cfg = match config::load_or_create() {
            Ok(c) => c,
            Err(e) => {
                self.note = Some(format!("Error: {e}"));
                self.refresh(false);
                return;
            }
        };
        if let Err(e) = cfg.validate() {
            self.note = Some(format!("Error: {e}"));
            self.refresh(false);
            return;
        }
        if cfg.openai_api_key.trim().is_empty() {
            self.note = Some("Error: set the OpenAI API key in Settings".into());
            self.refresh(false);
            return;
        }
        let listener = match std::net::TcpListener::bind(("127.0.0.1", cfg.port)) {
            Ok(l) => l,
            Err(e) => {
                self.note = Some(format!("Error: port {} unavailable: {e}", cfg.port));
                self.refresh(false);
                return;
            }
        };
        let port = cfg.port;
        let token = if cfg.anthropic_api_key.trim().is_empty() {
            "dummy".to_string()
        } else {
            cfg.anthropic_api_key.trim().to_string()
        };
        match server::spawn(cfg, listener) {
            Ok(tx) => {
                self.running = Some(tx);
                self.port = Some(port);
                // Point Claude Code at this proxy. Other settings are left alone.
                match claude_settings::apply(&format!("http://127.0.0.1:{port}"), &token) {
                    Ok(a) if a.changed => {
                        self.note = Some(format!("Claude settings updated: {}", a.path.display()))
                    }
                    Ok(_) => {}
                    Err(e) => self.note = Some(format!("Claude settings not updated: {e}")),
                }
            }
            Err(e) => self.note = Some(format!("Error: {e}")),
        }
        self.refresh(false);
    }

    fn stop(&mut self) {
        if let Some(tx) = self.running.take() {
            let _ = tx.send(());
        }
        self.port = None;
        self.refresh(false);
    }

    fn toggle(&mut self) {
        if self.is_running() {
            self.stop();
        } else {
            self.start();
        }
    }

    fn save(&mut self, value: Value) {
        self.note = None;
        let cfg: Config = match serde_json::from_value(value) {
            Ok(c) => c,
            Err(e) => {
                self.note = Some(format!("Error: invalid settings: {e}"));
                self.refresh(true);
                return;
            }
        };
        if let Err(e) = cfg.validate() {
            self.note = Some(format!("Error: {e}"));
            self.refresh(true);
            return;
        }
        if let Err(e) = config::save(&cfg) {
            self.note = Some(format!("Error: {e}"));
            self.refresh(true);
            return;
        }
        if self.is_running() {
            self.stop();
            self.start();
        }
        if self.note.is_none() {
            self.note = Some("Settings saved".into());
        }
        self.refresh(true);
    }

    fn copy_env(&mut self) {
        match config::load_or_create() {
            Ok(cfg) => {
                let mut snippet = format!("export ANTHROPIC_BASE_URL=http://127.0.0.1:{}", cfg.port);
                if !cfg.anthropic_api_key.is_empty() {
                    snippet.push_str(&format!("\nexport ANTHROPIC_API_KEY={}", cfg.anthropic_api_key));
                }
                self.note = Some(match pbcopy(&snippet) {
                    Ok(()) => "Copied env export to clipboard".into(),
                    Err(e) => format!("Error: {e}"),
                });
            }
            Err(e) => self.note = Some(format!("Error: {e}")),
        }
        self.refresh(false);
    }

    fn open_config(&mut self) {
        match config::config_path().and_then(|p| {
            config::load_or_create()?;
            Ok(p)
        }) {
            Ok(path) => {
                if let Err(e) = Command::new("open").arg("-t").arg(&path).spawn() {
                    self.note = Some(format!("Error: open config: {e}"));
                }
            }
            Err(e) => self.note = Some(format!("Error: {e}")),
        }
        self.refresh(false);
    }

    fn handle_ipc(&mut self, body: &str) {
        let msg: Value = match serde_json::from_str(body) {
            Ok(v) => v,
            Err(_) => return,
        };
        match msg["cmd"].as_str() {
            Some("ready") => self.refresh(true),
            Some("toggle") => self.toggle(),
            Some("save") => self.save(msg["config"].clone()),
            Some("copy") => self.copy_env(),
            Some("open_config") => self.open_config(),
            Some("test") => self.test_connection(),
            Some("restore_claude") => self.restore_claude_settings(),

            Some("activity") => {
                let rows = Value::Array(server::activity_snapshot());
                let _ = self
                    .webview
                    .evaluate_script(&format!("window.renderActivity({rows})"));
            }
            _ => {}
        }
    }

    /// Run the connection probe on a worker thread; result comes back as `window.renderTest`.
    fn restore_claude_settings(&mut self) {
        match claude_settings::restore() {
            Ok(a) if a.changed => self.note = Some(format!("Removed proxy keys from {}", a.path.display())),
            Ok(a) => self.note = Some(format!("Nothing to restore in {}", a.path.display())),
            Err(e) => self.note = Some(format!("Restore failed: {e}")),
        }
        self.refresh(false);
    }

    fn test_connection(&mut self) {
        let cfg = config::load_or_create().unwrap_or_default();
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let r = probe::run(&cfg);
            let js = format!(
                "window.renderTest({})",
                json!({"ok": r.ok, "message": r.message})
            );
            let _ = proxy.send_event(UserEvent::Eval(js));
        });
    }

    fn status_text(&self) -> String {
        match (self.is_running(), self.port) {
            (true, Some(p)) => format!("Running on 127.0.0.1:{p}"),
            _ => "Stopped".to_string(),
        }
    }

    /// Update tray and window. `fill` also loads saved settings into the form.
    fn refresh(&mut self, fill: bool) {
        let running = self.is_running();
        let status_text = self.status_text();

        self.status
            .set_text(self.note.clone().unwrap_or_else(|| format!("Proxy {status_text}")));
        self.toggle
            .set_text(if running { "Stop proxy" } else { "Start proxy" });
        if let Some(tray) = &self.tray {
            let _ = tray.set_icon(Some(make_icon(running)));
            let _ = tray.set_icon_as_template(true);
            let _ = tray.set_title(Some(if running { "Proxy: on" } else { "Proxy: off" }));
            let _ = tray.set_tooltip(Some(format!("ProxyOpenAIApp · {status_text}")));
        }

        let cfg = config::load_or_create().unwrap_or_default();
        let state = json!({
            "status": format!("Proxy {status_text}"),
            "running": running,
            "note": self.note.clone().unwrap_or_default(),
            "fill": fill,
            "config": cfg,
        });
        let _ = self.webview.evaluate_script(&format!("window.render({state})"));
    }
}

fn pbcopy(text: &str) -> Result<(), String> {
    let mut child = Command::new("pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("pbcopy: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("pbcopy write: {e}"))?;
    }
    child.wait().map_err(|e| format!("pbcopy wait: {e}"))?;
    Ok(())
}

fn main() {
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    // Regular app: Dock icon + menu bar item + window.
    event_loop.set_activation_policy(ActivationPolicy::Regular);
    let proxy = event_loop.create_proxy();
    let eval_proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("ProxyOpenAIApp")
        .with_inner_size(LogicalSize::new(1140.0, 810.0))
        .with_min_inner_size(LogicalSize::new(820.0, 580.0))
        .with_title_hidden(true)
        .with_titlebar_transparent(true)
        .with_fullsize_content_view(true)
        .build(&event_loop)
        .expect("create window");

    let webview = WebViewBuilder::new()
        .with_html(ui::HTML)
        .with_ipc_handler(move |req| {
            let _ = proxy.send_event(UserEvent::Ipc(req.body().clone()));
        })
        .build(&window)
        .expect("create webview");

    let status = MenuItem::with_id(MenuId::new("status"), "Proxy stopped", false, None);
    let toggle = MenuItem::with_id(MenuId::new(ID_TOGGLE), "Start proxy", true, None);
    let show = MenuItem::with_id(MenuId::new(ID_SHOW), "Show settings window", true, None);
    let copy = MenuItem::with_id(MenuId::new(ID_COPY), "Copy ANTHROPIC_BASE_URL export", true, None);
    let open_cfg = MenuItem::with_id(MenuId::new(ID_CONFIG), "Open config file…", true, None);
    let quit = MenuItem::with_id(MenuId::new(ID_QUIT), "Quit", true, None);

    let menu = Menu::new();
    let _ = menu.append(&status);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&show);
    let _ = menu.append(&toggle);
    let _ = menu.append(&copy);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&open_cfg);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit);

    let mut app = App {
        window,
        webview,
        tray: None,
        status,
        toggle,
        running: None,
        port: None,
        note: None,
        proxy: eval_proxy,
    };

    // Keep the menu alive for the tray's lifetime.
    let mut menu = Some(menu);

    event_loop.run(move |event, _target, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(200));

        match event {
            Event::NewEvents(StartCause::Init) => {
                let tray = TrayIconBuilder::new()
                    .with_menu(Box::new(menu.take().expect("menu set once")))
                    .with_tooltip("ProxyOpenAIApp · Proxy stopped")
                    .with_icon(make_icon(false))
                    .with_icon_as_template(true)
                    .with_title("Proxy: off")
                    .build();
                match tray {
                    Ok(t) => app.tray = Some(t),
                    Err(e) => {
                        eprintln!("failed to create menu bar item: {e}");
                        *flow = ControlFlow::Exit;
                        return;
                    }
                }
            }
            Event::UserEvent(UserEvent::Ipc(body)) => app.handle_ipc(&body),
            Event::UserEvent(UserEvent::Eval(js)) => {
                let _ = app.webview.evaluate_script(&js);
            }
            // Closing the window hides it; the app keeps running in Dock + menu bar.
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => app.window.set_visible(false),
            // Dock icon clicked while the window is hidden: bring it back.
            Event::Reopen { .. } => {
                app.window.set_visible(true);
                app.window.set_focus();
            }
            _ => {}
        }

        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            match ev.id.0.as_str() {
                ID_SHOW => {
                    app.window.set_visible(true);
                    app.window.set_focus();
                }
                ID_TOGGLE => app.toggle(),
                ID_COPY => app.copy_env(),
                ID_CONFIG => app.open_config(),
                ID_QUIT => {
                    app.stop();
                    *flow = ControlFlow::Exit;
                    return;
                }
                _ => {}
            }
        }
    });
}
