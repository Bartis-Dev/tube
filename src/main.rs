#![windows_subsystem = "windows"]
// tube: the original YouTube site in tabs and windows, one WebView2 per tab. A hidden tab keeps
// running while its video plays; once paused it is suspended (TrySuspend). Restored and
// middle-clicked tabs are only created when first shown.

mod instance;
mod model;
mod shortcut;

use model::{HOME, MAX_CLOSED, SETTINGS_URL, Session, Settings, Tabs, WinSession};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::windows::WindowExtWindows,
    platform::windows::IconExtWindows,
    window::{Fullscreen, Icon, Window, WindowBuilder, WindowId},
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
use webview2_com::{ContainsFullScreenElementChangedEventHandler, TrySuspendCompletedHandler};
use windows::core::Interface;
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewExtWindows};

const BAR_HEIGHT: f64 = 40.0;
const BAR_HTML: &str = include_str!("bar.html");
const SETTINGS_HTML: &str = include_str!("settings.html");
const PAGE_JS: &str = include_str!("page.js");
// YouTube pages hold more than one <video> (the hover preview player too), so "playing" looks at
// all of them and the position comes from the main player (#movie_player).
const STATE_JS: &str = "(() => { const vs = [...document.querySelectorAll('video')]; \
    const main = document.querySelector('#movie_player video'); \
    return { t: main ? main.currentTime : 0, playing: vs.some(v => !v.paused && !v.ended), href: location.href }; })()";
/// Windows closed within this many seconds of each other count as one "close all windows".
const BURST_GAP: f64 = 2.0;

type Target = EventLoopWindowTarget<Ev>;

#[derive(Debug)]
enum Ev {
    Bar(WindowId, String),
    Page(u64, String),
    Settings(String),
    Title(u64, String),
    Open(u64, String),
    State(u64, String),
    Fullscreen(u64, bool),
    /// A tab dropped on another window's tab bar, at the index that bar computed.
    Drop { tab: u64, to: WindowId, at: String },
    /// tube.exe was started again: open a new window in this instance.
    NewWindow,
    Tick,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum BarCmd {
    Activate { i: usize },
    Close { i: usize },
    Move { from: usize, to: usize },
    Detach { i: usize, x: f64, y: f64 },
    New,
    Paste,
    Settings,
    Back,
    Forward,
    Reload,
    Key { key: String },
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum SettingsCmd {
    Save { settings: Settings },
    Reopen { i: usize },
    Quitall,
    Shortcut { kind: String, on: bool },
}

#[derive(Deserialize)]
struct PageMsg {
    key: Option<String>,
    nav: Option<String>,
}

#[derive(Deserialize)]
struct State {
    t: f64,
    playing: bool,
    href: String,
}

struct Win {
    window: Window,
    bar: WebView,
    tabs: Tabs,
    /// The tab whose WebView is currently visible in this window.
    shown: Option<u64>,
    fullscreen: bool,
}

struct Closed {
    saved: WinSession,
    /// None for windows closed in an earlier run.
    at: Option<Instant>,
}

struct App {
    wins: HashMap<WindowId, Win>,
    /// Window order for the session file.
    order: Vec<WindowId>,
    closed: Vec<Closed>,
    live: HashMap<u64, WebView>,
    /// Hidden tabs that are not suspended yet, because their video was still playing.
    awake: HashSet<u64>,
    settings: Settings,
    ctx: WebContext,
    proxy: EventLoopProxy<Ev>,
    dir: std::path::PathBuf,
}

fn logical_size(w: &Window) -> LogicalSize<f64> {
    w.inner_size().to_logical(w.scale_factor())
}

fn content_rect(w: &Win) -> Rect {
    let size = logical_size(&w.window);
    let top = if w.fullscreen { 0.0 } else { BAR_HEIGHT };
    Rect {
        position: LogicalPosition::new(0.0, top).into(),
        size: LogicalSize::new(size.width, (size.height - top).max(0.0)).into(),
    }
}

fn bar_rect(w: &Win) -> Rect {
    Rect {
        position: LogicalPosition::new(0.0, 0.0).into(),
        size: LogicalSize::new(logical_size(&w.window).width, if w.fullscreen { 0.0 } else { BAR_HEIGHT }).into(),
    }
}

/// Top-left of the window's client area in logical screen coordinates.
fn client_origin(w: &Window) -> Option<LogicalPosition<f64>> {
    Some(w.inner_position().ok()?.to_logical(w.scale_factor()))
}

impl App {
    /// Which window holds tab `id`, and at which index.
    fn find(&self, id: u64) -> Option<(WindowId, usize)> {
        self.wins.iter().find_map(|(wid, w)| w.tabs.index_of(id).map(|i| (*wid, i)))
    }

    /// Opens a window and shows its active tab. `moving`: a live tab coming from another window,
    /// whose WebView is moved in before it is shown, so it neither reloads nor stops playing.
    fn new_window(&mut self, target: &Target, tabs: Tabs, bounds: Option<[f64; 4]>, moving: Option<u64>) -> WindowId {
        let mut wb = WindowBuilder::new().with_title("tube").with_window_icon(Icon::from_resource(1, None).ok()).with_min_inner_size(LogicalSize::new(480.0, 320.0));
        wb = match bounds {
            Some([x, y, w, h]) if on_screen(target, x, y) => wb.with_position(LogicalPosition::new(x, y)).with_inner_size(LogicalSize::new(w, h)),
            Some([_, _, w, h]) => wb.with_inner_size(LogicalSize::new(w, h)),
            None => wb.with_inner_size(LogicalSize::new(1280.0, 800.0)),
        };
        let window = wb.build(target).expect("create window");
        if let Some(wv) = moving.and_then(|id| self.live.get(&id)) {
            let _ = wv.reparent(window.hwnd());
        }
        let wid = window.id();
        let p = self.proxy.clone();
        let bar = WebViewBuilder::new_with_web_context(&mut self.ctx)
            .with_html(BAR_HTML)
            .with_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(logical_size(&window).width, BAR_HEIGHT).into(),
            })
            .with_ipc_handler(move |req| {
                let _ = p.send_event(Ev::Bar(wid, req.body().clone()));
            })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build_as_child(&window)
            .expect("create tab bar");
        self.wins.insert(wid, Win { window, bar, tabs, shown: None, fullscreen: false });
        self.order.push(wid);
        let active = self.wins[&wid].tabs.active;
        self.activate(wid, active);
        wid
    }

    fn page_script(&self) -> String {
        format!("window.__tube = {};\n{PAGE_JS}", serde_json::to_string(&self.settings).unwrap())
    }

    fn build_tab(&mut self, wid: WindowId, id: u64) {
        let w = &self.wins[&wid];
        let Some(i) = w.tabs.index_of(id) else { return };
        let tab = &w.tabs.list[i];
        let rect = content_rect(w);
        let builder = if tab.url == SETTINGS_URL {
            let p = self.proxy.clone();
            let html = SETTINGS_HTML.replace("/*DATA*/null", &self.settings_data().to_string().replace('<', "\\u003c"));
            WebViewBuilder::new_with_web_context(&mut self.ctx)
                .with_html(html)
                .with_ipc_handler(move |req| {
                    let _ = p.send_event(Ev::Settings(req.body().clone()));
                })
                .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
        } else {
            let url = model::resume_url(&tab.url, tab.time);
            let script = self.page_script();
            let (p1, p2) = (self.proxy.clone(), self.proxy.clone());
            WebViewBuilder::new_with_web_context(&mut self.ctx)
                .with_url(url)
                .with_initialization_script_for_main_only(script, true)
                .with_ipc_handler(move |req| {
                    let _ = p1.send_event(Ev::Page(id, req.body().clone()));
                })
                .with_navigation_handler(|url| {
                    if model::allowed(&url) {
                        return true;
                    }
                    open_external(&url);
                    false
                })
                .with_new_window_req_handler(move |url, _| {
                    // Ctrl/middle click and target=_blank: a background tab, like in a browser.
                    if model::allowed(&url) {
                        let _ = p2.send_event(Ev::Open(id, url));
                    } else {
                        open_external(&url);
                    }
                    NewWindowResponse::Deny
                })
        };
        let (p3, p4) = (self.proxy.clone(), self.proxy.clone());
        let wv = builder
            .with_bounds(rect)
            .with_visible(false)
            .with_document_title_changed_handler(move |title| {
                let _ = p3.send_event(Ev::Title(id, title));
            })
            .build_as_child(&self.wins[&wid].window)
            .expect("create tab webview");
        let handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(s) = sender {
                let mut on = windows::core::BOOL::default();
                unsafe { s.ContainsFullScreenElement(&mut on)? };
                let _ = p4.send_event(Ev::Fullscreen(id, on.as_bool()));
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe { wv.webview().add_ContainsFullScreenElementChanged(&handler, &mut token).expect("fullscreen handler") };
        self.live.insert(id, wv);
    }

    fn activate(&mut self, wid: WindowId, i: usize) {
        let Some(w) = self.wins.get_mut(&wid) else { return };
        if i >= w.tabs.list.len() {
            return;
        }
        w.tabs.activate(i);
        let id = w.tabs.list[i].id;
        let old = w.shown.replace(id);
        let leave_fullscreen = w.fullscreen && old != Some(id);
        // A tab that just moved to another window is not "left": it keeps running there.
        if let Some(old) = old.filter(|&o| o != id && w.tabs.index_of(o).is_some()) {
            self.leave(old);
        }
        if !self.live.contains_key(&id) {
            self.build_tab(wid, id);
        }
        self.awake.remove(&id);
        if leave_fullscreen {
            self.set_fullscreen(wid, false);
        }
        let w = &self.wins[&wid];
        let wv = &self.live[&id];
        let _ = wv.set_bounds(content_rect(w));
        let _ = wv.set_visible(true);
        let _ = wv.focus();
        self.render_bar(wid);
    }

    /// Hides a tab. It stays awake while its video plays and is suspended once it is paused.
    fn leave(&mut self, id: u64) {
        let Some(wv) = self.live.get(&id) else { return };
        let _ = wv.set_visible(false);
        self.awake.insert(id);
        self.poll(id);
    }

    fn poll(&self, id: u64) {
        let Some(wv) = self.live.get(&id) else { return };
        let p = self.proxy.clone();
        let _ = wv.evaluate_script_with_callback(STATE_JS, move |r| {
            let _ = p.send_event(Ev::State(id, r));
        });
    }

    fn is_shown(&self, id: u64) -> bool {
        self.wins.values().any(|w| w.shown == Some(id))
    }

    fn suspend(&mut self, id: u64) {
        self.awake.remove(&id);
        let Some(wv) = self.live.get(&id) else { return };
        if self.is_shown(id) {
            return;
        }
        // Windows trims the suspended renderer's memory with a delay of some seconds.
        let Ok(core) = wv.webview().cast::<ICoreWebView2_3>() else { return };
        let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = unsafe { core.TrySuspend(&handler) };
    }

    fn drop_tab(&mut self, id: u64) {
        self.live.remove(&id); // dropping the WebView destroys it
        self.awake.remove(&id);
    }

    /// Returns false when the last window is gone and the app should quit.
    fn close_tab(&mut self, wid: WindowId, i: usize) -> bool {
        let Some(w) = self.wins.get_mut(&wid) else { return true };
        if w.tabs.list.len() == 1 && i == 0 {
            return self.close_window(wid);
        }
        let Some(tab) = w.tabs.take(i) else { return true };
        if w.shown == Some(tab.id) {
            w.shown = None;
        }
        self.drop_tab(tab.id);
        let w = &self.wins[&wid];
        let (empty, unshown, next) = (w.tabs.list.is_empty(), w.shown.is_none(), w.tabs.active);
        if empty {
            return self.close_window(wid);
        }
        if unshown {
            self.activate(wid, next);
        } else {
            self.render_bar(wid);
        }
        true
    }

    /// Closes a window with its tabs, like a browser, and remembers it for "reopen".
    /// Returns false if it was the last one: then the app quits and the next start reopens it,
    /// together with the windows closed right before it (taskbar "Close all windows").
    fn close_window(&mut self, wid: WindowId) -> bool {
        let Some(w) = self.wins.get(&wid) else { return true };
        let saved = w.tabs.to_saved(window_bounds(w));
        if self.wins.len() == 1 {
            let ages: Vec<Option<f64>> = self.closed.iter().map(|c| c.at.map(|t| t.elapsed().as_secs_f64())).collect();
            let n = model::burst_len(&ages, BURST_GAP);
            let mut windows: Vec<WinSession> = self.closed.drain(..n).rev().map(|c| c.saved).collect();
            windows.push(saved);
            self.write_session(windows);
            return false;
        }
        self.remove_window(wid);
        self.closed.insert(0, Closed { saved, at: Some(Instant::now()) });
        self.closed.truncate(MAX_CLOSED);
        self.save();
        self.refresh_settings_pages();
        true
    }

    /// Drops a window and its tabs without remembering it.
    fn remove_window(&mut self, wid: WindowId) {
        if let Some(w) = self.wins.remove(&wid) {
            for t in &w.tabs.list {
                self.drop_tab(t.id);
            }
        }
        self.order.retain(|&o| o != wid);
    }

    fn reopen(&mut self, target: &Target, i: usize) {
        if i < self.closed.len() {
            let c = self.closed.remove(i);
            let wid = self.new_window(target, Tabs::from_saved(&c.saved), c.saved.bounds, None);
            self.wins[&wid].window.set_focus();
            self.save();
            self.refresh_settings_pages();
        }
    }

    /// A tab dragged out of the bar: onto another window's bar it joins that window,
    /// anywhere else it becomes a window of its own.
    fn detach(&mut self, target: &Target, wid: WindowId, i: usize, x: f64, y: f64) {
        let Some(id) = self.wins.get(&wid).and_then(|w| w.tabs.list.get(i)).map(|t| t.id) else { return };
        let over = self.wins.iter().find(|(other, w)| {
            **other != wid
                && client_origin(&w.window).is_some_and(|o| {
                    let size = logical_size(&w.window);
                    x >= o.x && x <= o.x + size.width && y >= o.y - 8.0 && y <= o.y + BAR_HEIGHT + 8.0
                })
        });
        if let Some((&to, w)) = over {
            // Ask that bar where between its tabs the drop landed; the answer comes back as Ev::Drop.
            let local = x - client_origin(&w.window).map_or(0.0, |o| o.x);
            let p = self.proxy.clone();
            let _ = w.bar.evaluate_script_with_callback(&format!("insertIndex({local})"), move |at| {
                let _ = p.send_event(Ev::Drop { tab: id, to, at });
            });
            return;
        }
        let w = self.wins.get_mut(&wid).unwrap();
        if w.tabs.list.len() < 2 {
            return;
        }
        let tab = w.tabs.take(i).unwrap();
        let was_shown = w.shown == Some(id);
        if was_shown {
            w.shown = None;
        }
        let size = logical_size(&w.window);
        // The new window appears under the cursor, grabbed roughly where the tab was held.
        let bounds = [x - 120.0, y - 20.0, size.width, size.height];
        let nid = self.new_window(target, Tabs::with_tab(tab), Some(bounds), Some(id));
        self.wins[&nid].window.set_focus();
        self.after_tab_left(wid, was_shown);
    }

    /// The source window after one of its tabs moved away: show the next tab, or close it if empty.
    fn after_tab_left(&mut self, wid: WindowId, was_shown: bool) {
        let w = &self.wins[&wid];
        if w.tabs.list.is_empty() {
            self.remove_window(wid);
        } else if was_shown {
            let next = w.tabs.active;
            self.activate(wid, next);
        } else {
            self.render_bar(wid);
        }
        self.save();
    }

    fn drop_on(&mut self, tab_id: u64, to: WindowId, at: usize) {
        let Some((from, i)) = self.find(tab_id) else { return };
        if from == to || !self.wins.contains_key(&to) {
            return;
        }
        let w = self.wins.get_mut(&from).unwrap();
        let tab = w.tabs.take(i).unwrap();
        let was_shown = w.shown == Some(tab_id);
        if was_shown {
            w.shown = None;
        }
        if let Some(wv) = self.live.get(&tab_id) {
            let _ = wv.reparent(self.wins[&to].window.hwnd());
        }
        let i = self.wins.get_mut(&to).unwrap().tabs.insert(tab, at);
        self.activate(to, i);
        self.wins[&to].window.set_focus();
        self.after_tab_left(from, was_shown);
    }

    fn settings_data(&self) -> serde_json::Value {
        let closed: Vec<_> = self
            .closed
            .iter()
            .map(|c| {
                let titles: Vec<&str> = c.saved.tabs.iter().map(|t| if t.title.is_empty() { t.url.as_str() } else { t.title.as_str() }).collect();
                serde_json::json!({ "tabs": titles })
            })
            .collect();
        let qualities: Vec<_> = model::QUALITIES.iter().map(|(id, label)| serde_json::json!({ "id": id, "label": label })).collect();
        let shell = serde_json::json!({ "startmenu": shortcut::exists("startmenu"), "autostart": shortcut::exists("autostart") });
        serde_json::json!({ "settings": self.settings, "qualities": qualities, "closed": closed, "shell": shell })
    }

    fn refresh_settings_pages(&self) {
        let script = format!("render({})", self.settings_data());
        for w in self.wins.values() {
            for t in w.tabs.list.iter().filter(|t| t.url == SETTINGS_URL) {
                if let Some(wv) = self.live.get(&t.id) {
                    let _ = wv.evaluate_script(&script);
                }
            }
        }
    }

    fn render_bar(&self, wid: WindowId) {
        let w = &self.wins[&wid];
        let tabs: Vec<_> = w
            .tabs
            .list
            .iter()
            .map(|t| serde_json::json!({ "title": if t.title.is_empty() { &t.url } else { &t.title } }))
            .collect();
        let data = serde_json::json!({ "tabs": tabs, "active": w.tabs.active });
        let _ = w.bar.evaluate_script(&format!("render({data})"));
    }

    fn key(&mut self, target: &Target, wid: WindowId, key: &str) -> bool {
        let n = self.wins[&wid].tabs.list.len();
        let active = self.wins[&wid].tabs.active;
        match key {
            "new" => self.new_tab(wid, HOME),
            "close" => return self.close_tab(wid, active),
            "next" => self.activate(wid, (active + 1) % n),
            "prev" => self.activate(wid, (active + n - 1) % n),
            "reopen" => self.reopen(target, 0),
            // Ctrl+9 is always the last tab, as in browsers.
            k if k.starts_with("tab") => {
                if let Ok(d) = k[3..].parse::<usize>() {
                    self.activate(wid, if d == 9 { n - 1 } else { d.saturating_sub(1).min(n - 1) });
                }
            }
            _ => {}
        }
        true
    }

    fn new_tab(&mut self, wid: WindowId, url: &str) {
        let Some(w) = self.wins.get_mut(&wid) else { return };
        let i = w.tabs.push(url);
        self.activate(wid, i);
    }

    fn open_settings(&mut self, wid: WindowId) {
        let found = self.wins[&wid].tabs.list.iter().position(|t| t.url == SETTINGS_URL);
        match found {
            Some(i) => self.activate(wid, i),
            None => self.new_tab(wid, SETTINGS_URL),
        }
    }

    fn script(&self, wid: WindowId, js: &str) {
        if let Some(wv) = self.wins[&wid].shown.and_then(|id| self.live.get(&id)) {
            let _ = wv.evaluate_script(js);
        }
    }

    fn bar_cmd(&mut self, target: &Target, wid: WindowId, cmd: BarCmd) -> bool {
        match cmd {
            BarCmd::Activate { i } => self.activate(wid, i),
            BarCmd::Close { i } => return self.close_tab(wid, i),
            BarCmd::Move { from, to } => {
                self.wins.get_mut(&wid).unwrap().tabs.move_tab(from, to);
                self.render_bar(wid);
            }
            BarCmd::Detach { i, x, y } => self.detach(target, wid, i, x, y),
            BarCmd::New => self.new_tab(wid, HOME),
            BarCmd::Paste => match clipboard_text().as_deref().and_then(model::youtube_link) {
                Some(url) => self.new_tab(wid, &url),
                None => {
                    let _ = self.wins[&wid].bar.evaluate_script("toast('No YouTube link in the clipboard')");
                }
            },
            BarCmd::Settings => self.open_settings(wid),
            BarCmd::Back => self.script(wid, "history.back()"),
            BarCmd::Forward => self.script(wid, "history.forward()"),
            BarCmd::Reload => self.script(wid, "location.reload()"),
            BarCmd::Key { key } => return self.key(target, wid, &key),
        }
        true
    }

    fn settings_cmd(&mut self, target: &Target, cmd: SettingsCmd) -> bool {
        match cmd {
            SettingsCmd::Save { settings } => {
                self.settings = settings.sanitized();
                let _ = model::save_json(&self.dir.join("settings.json"), &self.settings);
                // Running tabs pick the new values up for their next video.
                let js = format!("window.__tube = {};", serde_json::to_string(&self.settings).unwrap());
                for wv in self.live.values() {
                    let _ = wv.evaluate_script(&js);
                }
            }
            SettingsCmd::Reopen { i } => self.reopen(target, i),
            SettingsCmd::Shortcut { kind, on } => {
                // The page re-renders from the files, so a failed switch flips back.
                if let Err(e) = shortcut::set(&kind, on) {
                    self.refresh_settings_pages();
                    let msg = serde_json::to_string(&format!("Could not change the entry: {e}")).unwrap();
                    for t in self.wins.values().flat_map(|w| w.tabs.list.iter()).filter(|t| t.url == SETTINGS_URL) {
                        if let Some(wv) = self.live.get(&t.id) {
                            let _ = wv.evaluate_script(&format!("showError({msg})"));
                        }
                    }
                    return true;
                }
                self.refresh_settings_pages();
            }
            SettingsCmd::Quitall => {
                self.save();
                return false;
            }
        }
        true
    }

    fn set_fullscreen(&mut self, wid: WindowId, on: bool) {
        let w = self.wins.get_mut(&wid).unwrap();
        w.fullscreen = on;
        w.window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
        self.layout(wid);
    }

    fn layout(&self, wid: WindowId) {
        let Some(w) = self.wins.get(&wid) else { return };
        let _ = w.bar.set_bounds(bar_rect(w));
        let r = content_rect(w);
        for t in &w.tabs.list {
            if let Some(wv) = self.live.get(&t.id) {
                let _ = wv.set_bounds(r);
            }
        }
    }

    fn save(&self) {
        let windows = self.order.iter().filter_map(|wid| self.wins.get(wid)).map(|w| w.tabs.to_saved(window_bounds(w))).collect();
        self.write_session(windows);
    }

    fn write_session(&self, windows: Vec<WinSession>) {
        let closed = self.closed.iter().map(|c| c.saved.clone()).collect();
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = model::save_json(&self.dir.join("session.json"), &Session::new(windows, closed));
    }

    /// Returns false when the app should quit.
    fn handle(&mut self, target: &Target, ev: Ev) -> bool {
        match ev {
            Ev::Bar(wid, body) => {
                if self.wins.contains_key(&wid) {
                    if let Ok(cmd) = serde_json::from_str(&body) {
                        return self.bar_cmd(target, wid, cmd);
                    }
                }
            }
            Ev::Settings(body) => {
                if let Ok(cmd) = serde_json::from_str(&body) {
                    return self.settings_cmd(target, cmd);
                }
            }
            Ev::Page(id, body) => {
                dev_log(&self.dir, &format!("page {id}: {body}"));
                let (Ok(msg), Some((wid, i))) = (serde_json::from_str::<PageMsg>(&body), self.find(id)) else { return true };
                if let Some(url) = msg.nav {
                    self.wins.get_mut(&wid).unwrap().tabs.list[i].url = url;
                }
                if let Some(k) = msg.key {
                    return self.key(target, wid, &k);
                }
            }
            Ev::Title(id, title) => {
                if let Some((wid, i)) = self.find(id) {
                    let tab = &mut self.wins.get_mut(&wid).unwrap().tabs.list[i];
                    tab.title = if tab.url == SETTINGS_URL { "Settings".into() } else { model::clean_title(&title) };
                    self.render_bar(wid);
                }
            }
            Ev::Open(from, url) => {
                if let Some((wid, _)) = self.find(from) {
                    self.wins.get_mut(&wid).unwrap().tabs.open_background(&url);
                    self.render_bar(wid);
                }
            }
            Ev::State(id, json) => {
                let Some((wid, i)) = self.find(id) else { return true };
                let Ok(s) = serde_json::from_str::<State>(&json) else { return true };
                let tab = &mut self.wins.get_mut(&wid).unwrap().tabs.list[i];
                if tab.url != SETTINGS_URL {
                    tab.time = s.t;
                    tab.url = s.href;
                }
                if self.awake.contains(&id) && !s.playing {
                    self.suspend(id);
                }
            }
            Ev::Fullscreen(id, on) => {
                if let Some((wid, _)) = self.find(id) {
                    self.set_fullscreen(wid, on);
                }
            }
            Ev::Drop { tab, to, at } => {
                let at = at.trim().parse::<f64>().map_or(usize::MAX, |n| n.max(0.0) as usize);
                self.drop_on(tab, to, at);
            }
            Ev::NewWindow => {
                let wid = self.new_window(target, Tabs::from_saved(&WinSession::default()), None, None);
                self.wins[&wid].window.set_focus();
            }
            Ev::Tick => {
                // Positions of every running tab (shown or playing in the background), then save.
                let running: Vec<u64> = self.wins.values().filter_map(|w| w.shown).chain(self.awake.iter().copied()).collect();
                for id in running {
                    self.poll(id);
                }
                self.save();
            }
        }
        true
    }
}

/// Whether a saved window's title bar would land on a connected monitor.
fn on_screen(target: &Target, x: f64, y: f64) -> bool {
    target.available_monitors().any(|m| {
        let f = m.scale_factor();
        let p = m.position().to_logical::<f64>(f);
        let s = m.size().to_logical::<f64>(f);
        let (cx, cy) = (x + 100.0, y + 15.0);
        cx >= p.x && cx < p.x + s.width && cy >= p.y && cy < p.y + s.height
    })
}

fn window_bounds(w: &Win) -> Option<[f64; 4]> {
    if w.fullscreen || w.window.is_maximized() {
        return None;
    }
    let f = w.window.scale_factor();
    let pos = w.window.outer_position().ok()?.to_logical::<f64>(f);
    let size = w.window.inner_size().to_logical::<f64>(f);
    Some([pos.x, pos.y, size.width, size.height])
}

/// With TUBE_LOG set, page messages (including the applied quality and volume) go to debug.log.
fn dev_log(dir: &std::path::Path, line: &str) {
    use std::io::Write;
    if std::env::var_os("TUBE_LOG").is_none() {
        return;
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("debug.log")) {
        let _ = writeln!(f, "{line}");
    }
}

/// A panic shows a message box and writes crash.log; the app has no console to print to.
fn crash_dialog(dir: std::path::PathBuf) {
    std::panic::set_hook(Box::new(move |info| {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
        let _ = std::fs::write(dir.join("crash.log"), info.to_string());
        let text = format!(
            "tube stopped because of an error:\n\n{info}\n\nIf this happens at start, the Microsoft Edge WebView2 runtime may be missing:\nhttps://developer.microsoft.com/microsoft-edge/webview2/\n\nDetails: {}",
            dir.join("crash.log").display()
        );
        unsafe { MessageBoxW(None, &windows::core::HSTRING::from(text), windows::core::w!("tube"), MB_ICONERROR) };
    }));
}

fn open_external(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let _ = std::process::Command::new(format!(r"{windir}\System32\rundll32.exe")).args(["url.dll,FileProtocolHandler", url]).spawn();
    }
}

fn clipboard_text() -> Option<String> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    unsafe {
        OpenClipboard(None).ok()?;
        let read = || -> Option<String> {
            let h: HANDLE = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        };
        let text = read();
        let _ = CloseClipboard();
        text
    }
}

fn main() {
    let dir = model::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    crash_dialog(dir.clone());
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // A second tube.exe only asks the running one for a new window and exits.
    let p = proxy.clone();
    if !instance::claim(&dir, move || {
        let _ = p.send_event(Ev::NewWindow);
    }) {
        return;
    }

    let (windows, closed) = model::load_json::<Session>(&dir.join("session.json")).into_parts();
    let settings = model::load_json::<Settings>(&dir.join("settings.json")).sanitized();
    let mut app = App {
        wins: HashMap::new(),
        order: Vec::new(),
        closed: closed.into_iter().map(|saved| Closed { saved, at: None }).collect(),
        live: HashMap::new(),
        awake: HashSet::new(),
        settings,
        ctx: WebContext::new(Some(dir.join("webview"))),
        proxy: proxy.clone(),
        dir,
    };
    for s in &windows {
        app.new_window(&event_loop, Tabs::from_saved(s), s.bounds, None);
    }

    std::thread::spawn(move || {
        while proxy.send_event(Ev::Tick).is_ok() {
            std::thread::sleep(Duration::from_secs(5));
        }
    });

    let mut quit = false;
    event_loop.run(move |event, target, flow| {
        if quit {
            *flow = ControlFlow::Exit;
            return;
        }
        *flow = ControlFlow::Wait;
        let keep = match event {
            Event::UserEvent(ev) => app.handle(target, ev),
            Event::WindowEvent { window_id, event: WindowEvent::Resized(_), .. } => {
                app.layout(window_id);
                true
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => app.close_window(window_id),
            _ => true,
        };
        if !keep {
            quit = true;
            *flow = ControlFlow::Exit;
        }
    });
}
