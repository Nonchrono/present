mod updater;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
#[cfg(not(target_os = "macos"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
#[cfg(target_os = "macos")]
use tauri::{LogicalPosition, LogicalSize};
#[cfg(not(target_os = "macos"))]
use tauri::{PhysicalPosition, PhysicalSize};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, Monitor, State, WebviewWindow,
};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

#[derive(Debug, Clone, Deserialize)]
struct HitRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MonitorKey {
    name: Option<String>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

impl MonitorKey {
    fn from_monitor(m: &Monitor) -> Self {
        let pos = m.position();
        let size = m.size();
        Self {
            name: m.name().cloned(),
            x: pos.x,
            y: pos.y,
            w: size.width,
            h: size.height,
        }
    }
}

type SelectedMonitorState = Arc<Mutex<Option<MonitorKey>>>;
type MonitorMenuState = Arc<Mutex<Vec<(MonitorKey, CheckMenuItem<tauri::Wry>)>>>;

struct AppState {
    hit_rects: Arc<Mutex<Vec<HitRect>>>,
    is_dragging: Arc<AtomicBool>,
    settings: Arc<Mutex<AppSettings>>,
    prop_menu_items: Arc<Mutex<HashMap<String, CheckMenuItem<tauri::Wry>>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PropPositions {
    tree_x_ratio: f64,
    gift_x_ratios: Vec<f64>,
    #[serde(default)]
    parfait_x_ratio: Option<f64>,
    #[serde(default)]
    binyoyo_x_ratio: Option<f64>,
}

const CHARACTER_IDS: [&str; 7] = [
    "chiikawa",
    "hachiware",
    "usagi",
    "shisa",
    "momonga",
    "kani",
    "rakko",
];
const PROP_IDS: [&str; 5] = ["tree", "gifts", "snow", "parfait", "binyoyo"];

fn default_true() -> bool {
    true
}

fn default_characters() -> HashMap<String, bool> {
    CHARACTER_IDS
        .iter()
        .map(|&id| (id.to_string(), true))
        .collect()
}

fn default_props() -> HashMap<String, bool> {
    PROP_IDS.iter().map(|&id| (id.to_string(), true)).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppSettings {
    #[serde(default = "default_true")]
    autostart: bool,
    #[serde(default)]
    always_on_top: bool,
    #[serde(default)]
    click_through: bool,
    #[serde(default)]
    power_saver: bool,
    #[serde(default)]
    selected_monitor: Option<MonitorKey>,
    #[serde(default = "default_characters")]
    characters: HashMap<String, bool>,
    #[serde(default = "default_props")]
    props: HashMap<String, bool>,
    #[serde(default)]
    prop_positions: Option<PropPositions>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            autostart: true,
            always_on_top: false,
            click_through: false,
            power_saver: false,
            selected_monitor: None,
            characters: default_characters(),
            props: default_props(),
            prop_positions: None,
        }
    }
}

impl AppSettings {
    fn normalize(&mut self) {
        for id in CHARACTER_IDS {
            self.characters.entry(id.to_string()).or_insert(true);
        }
        for id in PROP_IDS {
            self.props.entry(id.to_string()).or_insert(true);
        }
    }

    fn is_char_enabled(&self, id: &str) -> bool {
        *self.characters.get(id).unwrap_or(&true)
    }

    fn is_prop_enabled(&self, id: &str) -> bool {
        *self.props.get(id).unwrap_or(&true)
    }
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join("settings.json"))
}

fn load_settings(app: &AppHandle) -> AppSettings {
    let Some(path) = settings_path(app) else {
        return AppSettings::default();
    };

    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&content) {
            parsed.normalize();
            return parsed;
        }
    }

    let defaults = AppSettings::default();
    save_settings(app, &defaults);
    defaults
}

fn save_settings(app: &AppHandle, settings: &AppSettings) {
    let Some(path) = settings_path(app) else {
        return;
    };

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = fs::write(path, json);
    }
}

fn update_settings<F>(app: &AppHandle, settings_state: &Arc<Mutex<AppSettings>>, mutate: F)
where
    F: FnOnce(&mut AppSettings),
{
    if let Ok(mut guard) = settings_state.lock() {
        mutate(&mut guard);
        save_settings(app, &guard);
    }
}

fn sync_autostart_on_launch(app: &AppHandle, settings: &AppSettings) -> bool {
    let autolaunch = app.autolaunch();

    #[cfg(target_os = "macos")]
    if std::env::current_exe()
        .map(|p| updater::is_macos_app_translocated(&p))
        .unwrap_or(false)
    {
        // Do not overwrite LaunchAgent with an ephemeral AppTranslocation path.
        return autolaunch.is_enabled().unwrap_or(false);
    }

    if settings.autostart {
        // Re-enable on launch so portable builds moved to a new folder update their startup path.
        if let Err(err) = autolaunch.enable() {
            eprintln!("Failed to enable autostart: {err}");
        }
    } else if autolaunch.is_enabled().unwrap_or(false) {
        if let Err(err) = autolaunch.disable() {
            eprintln!("Failed to disable autostart: {err}");
        }
    }

    autolaunch.is_enabled().unwrap_or(settings.autostart)
}

fn list_sorted_monitors(window: &WebviewWindow) -> Vec<Monitor> {
    let mut monitors = window.available_monitors().unwrap_or_default();
    monitors.sort_by(|a, b| {
        #[cfg(target_os = "macos")]
        let key_a = (
            (a.position().x as f64 / a.scale_factor()).round() as i32,
            (a.position().y as f64 / a.scale_factor()).round() as i32,
            a.name().cloned().unwrap_or_default(),
        );
        #[cfg(target_os = "macos")]
        let key_b = (
            (b.position().x as f64 / b.scale_factor()).round() as i32,
            (b.position().y as f64 / b.scale_factor()).round() as i32,
            b.name().cloned().unwrap_or_default(),
        );

        #[cfg(not(target_os = "macos"))]
        let key_a = (
            a.position().x,
            a.position().y,
            a.name().cloned().unwrap_or_default(),
        );
        #[cfg(not(target_os = "macos"))]
        let key_b = (
            b.position().x,
            b.position().y,
            b.name().cloned().unwrap_or_default(),
        );

        key_a.cmp(&key_b)
    });
    monitors
}

fn format_monitor_label(idx: usize, m: &Monitor, is_primary: bool) -> String {
    #[cfg(target_os = "macos")]
    let (disp_w, disp_h) = {
        let scale = m.scale_factor();
        (
            (m.size().width as f64 / scale).round() as u32,
            (m.size().height as f64 / scale).round() as u32,
        )
    };
    #[cfg(not(target_os = "macos"))]
    let (disp_w, disp_h) = (m.size().width, m.size().height);

    if is_primary {
        format!("화면 {} - 주 화면 ({}×{})", idx + 1, disp_w, disp_h)
    } else {
        format!("화면 {} ({}×{})", idx + 1, disp_w, disp_h)
    }
}

fn fit_window_to_monitor(window: &WebviewWindow, monitor: &Monitor) {
    // Use work_area() so the overlay excludes the macOS Dock & Menu Bar and Windows Taskbar!
    // Characters walking along the bottom of the window will sit cleanly right above the Dock.
    let work = monitor.work_area();

    #[cfg(target_os = "macos")]
    {
        let scale = monitor.scale_factor();
        let x = work.position.x as f64 / scale;
        let y = work.position.y as f64 / scale;
        let w = (work.size.width as f64 / scale).max(320.0);
        let h = (work.size.height as f64 / scale).max(200.0);

        // Move to target monitor, resize, then anchor top-left (AppKit setContentSize anchors bottom-left).
        let _ = window.set_position(LogicalPosition::new(x, y));
        let _ = window.set_size(LogicalSize::new(w, h));
        let _ = window.set_position(LogicalPosition::new(x, y));
    }

    #[cfg(not(target_os = "macos"))]
    {
        let x = work.position.x;
        let y = work.position.y;
        let w = work.size.width.max(320);
        let h = work.size.height.max(200);

        // Move first so the window enters the target monitor's DPI context, resize, then re-anchor position.
        let _ = window.set_position(PhysicalPosition::new(x, y));
        let _ = window.set_size(PhysicalSize::new(w, h));
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
}

fn resolve_target_monitor(
    window: &WebviewWindow,
    selected_key: &Option<MonitorKey>,
) -> Option<Monitor> {
    let monitors = list_sorted_monitors(window);
    if let Some(key) = selected_key {
        if let Some(found) = monitors.iter().find(|m| MonitorKey::from_monitor(m) == *key) {
            return Some(found.clone());
        }
    }
    window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())
        .or_else(|| monitors.into_iter().next())
}

fn fit_window_to_selected_monitor(
    window: &WebviewWindow,
    selected_monitor: &SelectedMonitorState,
) {
    let key = selected_monitor.lock().ok().and_then(|g| g.clone());
    if let Some(monitor) = resolve_target_monitor(window, &key) {
        fit_window_to_monitor(window, &monitor);
    }
}

fn clear_submenu(submenu: &Submenu<tauri::Wry>) {
    if let Ok(items) = submenu.items() {
        for _ in 0..items.len() {
            let _ = submenu.remove_at(0);
        }
    }
}

fn rebuild_screen_submenu(
    app: &AppHandle,
    submenu: &Submenu<tauri::Wry>,
    window: &WebviewWindow,
    selected_monitor: &SelectedMonitorState,
    monitor_items: &MonitorMenuState,
) -> Vec<MonitorKey> {
    let monitors = list_sorted_monitors(window);
    let primary_key = window
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| MonitorKey::from_monitor(&m));
    let current_key = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| MonitorKey::from_monitor(&m));

    let keys: Vec<MonitorKey> = monitors.iter().map(MonitorKey::from_monitor).collect();

    let active_key = {
        let mut sel = selected_monitor.lock().unwrap();
        let valid = sel.as_ref().is_some_and(|k| keys.contains(k));
        if !valid {
            let fallback = current_key
                .filter(|k| keys.contains(k))
                .or_else(|| primary_key.clone().filter(|k| keys.contains(k)))
                .or_else(|| keys.first().cloned());
            *sel = fallback;
        }
        sel.clone()
    };

    clear_submenu(submenu);

    let mut new_entries = Vec::with_capacity(monitors.len());
    for (idx, m) in monitors.iter().enumerate() {
        let key = MonitorKey::from_monitor(m);
        let is_primary = primary_key.as_ref() == Some(&key);
        let is_checked = active_key.as_ref() == Some(&key);
        let label = format_monitor_label(idx, m, is_primary);
        let id = format!("screen_select_{idx}");
        if let Ok(item) = CheckMenuItem::with_id(app, id, label, true, is_checked, None::<&str>) {
            let _ = submenu.append(&item);
            new_entries.push((key, item));
        }
    }

    if monitors.len() <= 1 {
        if let Ok(hint) = MenuItem::with_id(
            app,
            "screen_single_hint",
            "추가 화면이 연결되면 여기에 표시돼요",
            false,
            None::<&str>,
        ) {
            let _ = submenu.append(&hint);
        }
    }

    if let Ok(sep) = PredefinedMenuItem::separator(app) {
        let _ = submenu.append(&sep);
    }
    if let Ok(refresh) = MenuItem::with_id(
        app,
        "screen_refresh",
        "화면 목록 새로고침",
        true,
        None::<&str>,
    ) {
        let _ = submenu.append(&refresh);
    }

    if let Ok(mut guard) = monitor_items.lock() {
        *guard = new_entries;
    }

    keys
}

#[tauri::command]
fn update_hit_rects(state: State<'_, AppState>, rects: Vec<HitRect>, dragging: bool) {
    state.is_dragging.store(dragging, Ordering::Relaxed);
    if let Ok(mut guard) = state.hit_rects.lock() {
        *guard = rects;
    }
}

#[tauri::command]
fn get_initial_state(state: State<'_, AppState>) -> AppSettings {
    state
        .settings
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn save_prop_positions(app: AppHandle, state: State<'_, AppState>, positions: PropPositions) {
    update_settings(&app, &state.settings, |s| {
        s.prop_positions = Some(positions);
    });
}

#[tauri::command]
fn set_prop_enabled(app: AppHandle, state: State<'_, AppState>, id: String, enabled: bool) {
    update_settings(&app, &state.settings, |s| {
        s.props.insert(id.clone(), enabled);
    });
    if let Ok(items) = state.prop_menu_items.lock() {
        if let Some(item) = items.get(&id) {
            let _ = item.set_checked(enabled);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let hit_rects = Arc::new(Mutex::new(Vec::<HitRect>::new()));
    let locked_click_through = Arc::new(AtomicBool::new(false));
    let is_dragging = Arc::new(AtomicBool::new(false));
    let selected_monitor: SelectedMonitorState = Arc::new(Mutex::new(None));
    let monitor_items: MonitorMenuState = Arc::new(Mutex::new(Vec::new()));
    let settings_state = Arc::new(Mutex::new(AppSettings::default()));
    let prop_menu_items = Arc::new(Mutex::new(HashMap::new()));

    let state = AppState {
        hit_rects: hit_rects.clone(),
        is_dragging: is_dragging.clone(),
        settings: settings_state.clone(),
        prop_menu_items: prop_menu_items.clone(),
    };

    let poll_rects = hit_rects.clone();
    let poll_locked = locked_click_through.clone();
    let poll_dragging = is_dragging.clone();
    let tray_locked = locked_click_through.clone();
    let setup_settings = settings_state.clone();
    let setup_prop_items = prop_menu_items.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.emit("tray-visibility-changed", true);
                let _ = w.emit("tray-notify", "이미 실행 중이에요!".to_string());
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            update_hit_rects,
            get_initial_state,
            save_prop_positions,
            set_prop_enabled
        ])
        .setup(move |app| {
            // On macOS, run as an Accessory app so it lives cleanly in the menu bar without cluttering the Dock
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            // Load persisted settings before window & tray initialization
            let initial_settings = load_settings(app.handle());
            if let Ok(mut guard) = setup_settings.lock() {
                *guard = initial_settings.clone();
            }
            locked_click_through.store(initial_settings.click_through, Ordering::Relaxed);
            if let Some(saved_mon) = initial_settings.selected_monitor.clone() {
                if let Ok(mut sel) = selected_monitor.lock() {
                    *sel = Some(saved_mon);
                }
            }

            if let Some(window) = app.get_webview_window("main") {
                fit_window_to_selected_monitor(&window, &selected_monitor);
                let _ = window.set_always_on_top(initial_settings.always_on_top);
                let _ = window.set_ignore_cursor_events(true);

                // Background cursor hit-testing loop:
                // Only capture mouse events when cursor hovers over a character, tree, or gift box!
                let win_for_poll = window.clone();
                std::thread::spawn(move || {
                    let mut currently_ignoring = true;
                    #[cfg(target_os = "macos")]
                    let mut cached_primary_scale = win_for_poll
                        .primary_monitor()
                        .ok()
                        .flatten()
                        .map(|m| m.scale_factor())
                        .unwrap_or(1.0);
                    #[cfg(target_os = "macos")]
                    let mut tick_count: u32 = 0;

                    loop {
                        if !win_for_poll.is_visible().unwrap_or(false) {
                            std::thread::sleep(Duration::from_millis(250));
                            continue;
                        }
                        std::thread::sleep(Duration::from_millis(32));

                        #[cfg(target_os = "macos")]
                        {
                            tick_count = tick_count.wrapping_add(1);
                            if tick_count % 32 == 0 {
                                if let Some(primary) = win_for_poll.primary_monitor().ok().flatten()
                                {
                                    cached_primary_scale = primary.scale_factor();
                                }
                            }
                        }

                        let should_ignore = if poll_locked.load(Ordering::Relaxed) {
                            true
                        } else if poll_dragging.load(Ordering::Relaxed) {
                            false
                        } else if let (Ok(cursor), Ok(win_pos), Ok(scale)) = (
                            win_for_poll.cursor_position(),
                            win_for_poll.outer_position(),
                            win_for_poll.scale_factor(),
                        ) {
                            // On macOS, tao scales cursor_position() by primary_monitor().scale_factor()
                            // while outer_position() uses the window's monitor scale_factor().
                            #[cfg(target_os = "macos")]
                            let (lx, ly) = (
                                cursor.x / cached_primary_scale - win_pos.x as f64 / scale,
                                cursor.y / cached_primary_scale - win_pos.y as f64 / scale,
                            );
                            #[cfg(not(target_os = "macos"))]
                            let (lx, ly) = (
                                (cursor.x - win_pos.x as f64) / scale,
                                (cursor.y - win_pos.y as f64) / scale,
                            );

                            let hit = poll_rects
                                .lock()
                                .map(|rects| {
                                    rects.iter().any(|r| {
                                        lx >= r.x
                                            && lx <= r.x + r.w
                                            && ly >= r.y
                                            && ly <= r.y + r.h
                                    })
                                })
                                .unwrap_or(false);
                            !hit
                        } else {
                            true
                        };

                        if should_ignore != currently_ignoring {
                            if win_for_poll.set_ignore_cursor_events(should_ignore).is_ok() {
                                currently_ignoring = should_ignore;
                            }
                        }
                    }
                });
            }

            // Initialize auto-start (enabled by default, persisted in settings.json)
            let autostart_enabled = sync_autostart_on_launch(app.handle(), &initial_settings);

            // --- Right-click menu on the `present` tray icon ---
            let char_chiikawa = CheckMenuItem::with_id(app, "char_chiikawa", "치이카와", true, initial_settings.is_char_enabled("chiikawa"), None::<&str>)?;
            let char_hachiware = CheckMenuItem::with_id(app, "char_hachiware", "하치와레", true, initial_settings.is_char_enabled("hachiware"), None::<&str>)?;
            let char_usagi = CheckMenuItem::with_id(app, "char_usagi", "우사기", true, initial_settings.is_char_enabled("usagi"), None::<&str>)?;
            let char_shisa = CheckMenuItem::with_id(app, "char_shisa", "시사", true, initial_settings.is_char_enabled("shisa"), None::<&str>)?;
            let char_momonga = CheckMenuItem::with_id(app, "char_momonga", "모몽가", true, initial_settings.is_char_enabled("momonga"), None::<&str>)?;
            let char_kani = CheckMenuItem::with_id(app, "char_kani", "카니", true, initial_settings.is_char_enabled("kani"), None::<&str>)?;
            let char_rakko = CheckMenuItem::with_id(app, "char_rakko", "랏코", true, initial_settings.is_char_enabled("rakko"), None::<&str>)?;

            let char_submenu = Submenu::with_items(
                app,
                "캐릭터 선택",
                true,
                &[
                    &char_chiikawa,
                    &char_hachiware,
                    &char_usagi,
                    &char_shisa,
                    &char_momonga,
                    &char_kani,
                    &char_rakko,
                ],
            )?;

            let prop_tree = CheckMenuItem::with_id(app, "prop_tree", "크리스마스 트리", true, initial_settings.is_prop_enabled("tree"), None::<&str>)?;
            let prop_gifts = CheckMenuItem::with_id(app, "prop_gifts", "선물 상자", true, initial_settings.is_prop_enabled("gifts"), None::<&str>)?;
            let prop_parfait = CheckMenuItem::with_id(app, "prop_parfait", "딸기 파르페", true, initial_settings.is_prop_enabled("parfait"), None::<&str>)?;
            let prop_binyoyo = CheckMenuItem::with_id(app, "prop_binyoyo", "빈요요", true, initial_settings.is_prop_enabled("binyoyo"), None::<&str>)?;
            let prop_snow = CheckMenuItem::with_id(app, "prop_snow", "눈 내리기", true, initial_settings.is_prop_enabled("snow"), None::<&str>)?;

            if let Ok(mut map) = setup_prop_items.lock() {
                map.insert("tree".to_string(), prop_tree.clone());
                map.insert("gifts".to_string(), prop_gifts.clone());
                map.insert("parfait".to_string(), prop_parfait.clone());
                map.insert("binyoyo".to_string(), prop_binyoyo.clone());
                map.insert("snow".to_string(), prop_snow.clone());
            }

            let prop_submenu = Submenu::with_items(
                app,
                "장식 선택",
                true,
                &[&prop_tree, &prop_gifts, &prop_parfait, &prop_binyoyo, &prop_snow],
            )?;

            let screen_submenu = Submenu::new(app, "화면 선택", true)?;
            if let Some(window) = app.get_webview_window("main") {
                let initial_keys = rebuild_screen_submenu(
                    app.handle(),
                    &screen_submenu,
                    &window,
                    &selected_monitor,
                    &monitor_items,
                );

                // Watch for display hot-plug or layout changes every 3 seconds
                let watch_app = app.handle().clone();
                let watch_window = window.clone();
                let watch_submenu = screen_submenu.clone();
                let watch_selected = selected_monitor.clone();
                let watch_items = monitor_items.clone();
                std::thread::spawn(move || {
                    let mut last_keys = initial_keys;
                    loop {
                        std::thread::sleep(Duration::from_secs(3));
                        let current_keys: Vec<MonitorKey> = list_sorted_monitors(&watch_window)
                            .iter()
                            .map(MonitorKey::from_monitor)
                            .collect();
                        if current_keys != last_keys {
                            last_keys = current_keys;
                            let app_cb = watch_app.clone();
                            let win_cb = watch_window.clone();
                            let sub_cb = watch_submenu.clone();
                            let sel_cb = watch_selected.clone();
                            let items_cb = watch_items.clone();
                            let _ = watch_app.run_on_main_thread(move || {
                                let _ = rebuild_screen_submenu(
                                    &app_cb,
                                    &sub_cb,
                                    &win_cb,
                                    &sel_cb,
                                    &items_cb,
                                );
                                fit_window_to_selected_monitor(&win_cb, &sel_cb);
                                let _ = win_cb.emit("tray-monitor-changed", ());
                            });
                        }
                    }
                });
            }

            let sep1 = PredefinedMenuItem::separator(app)?;
            let jump_all = MenuItem::with_id(app, "jump_all", "다 같이 점프!", true, None::<&str>)?;
            let toggle_pin = CheckMenuItem::with_id(
                app,
                "toggle_pin",
                "항상 위에 고정",
                true,
                initial_settings.always_on_top,
                None::<&str>,
            )?;
            let toggle_click_through = CheckMenuItem::with_id(
                app,
                "toggle_click_through",
                "클릭 통과 모드 (잠금)",
                true,
                initial_settings.click_through,
                None::<&str>,
            )?;
            let toggle_power_saver = CheckMenuItem::with_id(
                app,
                "toggle_power_saver",
                "절전 모드 (30 FPS)",
                true,
                initial_settings.power_saver,
                None::<&str>,
            )?;
            let toggle_autostart = CheckMenuItem::with_id(
                app,
                "toggle_autostart",
                "컴퓨터 시작 시 자동 실행",
                true,
                autostart_enabled,
                None::<&str>,
            )?;
            let toggle_show = MenuItem::with_id(app, "toggle_show", "위젯 보이기 / 숨기기", true, None::<&str>)?;
            let reset_pos = MenuItem::with_id(app, "reset_pos", "화면 크기 다시 맞추기", true, None::<&str>)?;
            let check_update = MenuItem::with_id(
                app,
                "check_update",
                format!("업데이트 확인 (v{})", env!("CARGO_PKG_VERSION")),
                true,
                None::<&str>,
            )?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;

            #[cfg(target_os = "macos")]
            let version_info = MenuItem::with_id(
                app,
                "version_info",
                format!("선물 (present) v{}", env!("CARGO_PKG_VERSION")),
                false,
                None::<&str>,
            )?;
            #[cfg(target_os = "macos")]
            let sep_ver = PredefinedMenuItem::separator(app)?;

            #[cfg(target_os = "macos")]
            let menu = Menu::with_items(
                app,
                &[
                    &version_info,
                    &sep_ver,
                    &char_submenu,
                    &prop_submenu,
                    &screen_submenu,
                    &sep1,
                    &jump_all,
                    &toggle_pin,
                    &toggle_click_through,
                    &toggle_power_saver,
                    &toggle_autostart,
                    &toggle_show,
                    &reset_pos,
                    &check_update,
                    &sep2,
                    &quit,
                ],
            )?;

            #[cfg(not(target_os = "macos"))]
            let menu = Menu::with_items(
                app,
                &[
                    &char_submenu,
                    &prop_submenu,
                    &screen_submenu,
                    &sep1,
                    &jump_all,
                    &toggle_pin,
                    &toggle_click_through,
                    &toggle_power_saver,
                    &toggle_autostart,
                    &toggle_show,
                    &reset_pos,
                    &check_update,
                    &sep2,
                    &quit,
                ],
            )?;

            let c_chiikawa = char_chiikawa.clone();
            let c_hachiware = char_hachiware.clone();
            let c_usagi = char_usagi.clone();
            let c_shisa = char_shisa.clone();
            let c_momonga = char_momonga.clone();
            let c_kani = char_kani.clone();
            let c_rakko = char_rakko.clone();
            let p_tree = prop_tree.clone();
            let p_gifts = prop_gifts.clone();
            let p_parfait = prop_parfait.clone();
            let p_binyoyo = prop_binyoyo.clone();
            let p_snow = prop_snow.clone();
            let pin_item = toggle_pin.clone();
            let click_item = toggle_click_through.clone();
            let power_saver_item = toggle_power_saver.clone();
            let autostart_item = toggle_autostart.clone();
            let menu_screen_submenu = screen_submenu.clone();
            let menu_selected_monitor = selected_monitor.clone();
            let menu_monitor_items = monitor_items.clone();
            let menu_settings = setup_settings.clone();

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("선물 (present)")
                .show_menu_on_left_click(cfg!(target_os = "macos"))
                .on_menu_event(move |app, event| {
                    let id = event.id.as_ref();
                    match id {
                        "char_chiikawa" => {
                            let enabled = c_chiikawa.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.characters.insert("chiikawa".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "chiikawa", "enabled": enabled }));
                            }
                        }
                        "char_hachiware" => {
                            let enabled = c_hachiware.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.characters.insert("hachiware".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "hachiware", "enabled": enabled }));
                            }
                        }
                        "char_usagi" => {
                            let enabled = c_usagi.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.characters.insert("usagi".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "usagi", "enabled": enabled }));
                            }
                        }
                        "char_shisa" => {
                            let enabled = c_shisa.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.characters.insert("shisa".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "shisa", "enabled": enabled }));
                            }
                        }
                        "char_momonga" => {
                            let enabled = c_momonga.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.characters.insert("momonga".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "momonga", "enabled": enabled }));
                            }
                        }
                        "char_kani" => {
                            let enabled = c_kani.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.characters.insert("kani".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "kani", "enabled": enabled }));
                            }
                        }
                        "char_rakko" => {
                            let enabled = c_rakko.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.characters.insert("rakko".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "rakko", "enabled": enabled }));
                            }
                        }
                        "prop_tree" => {
                            let enabled = p_tree.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.props.insert("tree".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-prop", serde_json::json!({ "id": "tree", "enabled": enabled }));
                            }
                        }
                        "prop_gifts" => {
                            let enabled = p_gifts.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.props.insert("gifts".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-prop", serde_json::json!({ "id": "gifts", "enabled": enabled }));
                            }
                        }
                        "prop_parfait" => {
                            let enabled = p_parfait.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.props.insert("parfait".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-prop", serde_json::json!({ "id": "parfait", "enabled": enabled }));
                            }
                        }
                        "prop_binyoyo" => {
                            let enabled = p_binyoyo.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.props.insert("binyoyo".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-prop", serde_json::json!({ "id": "binyoyo", "enabled": enabled }));
                            }
                        }
                        "prop_snow" => {
                            let enabled = p_snow.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.props.insert("snow".to_string(), enabled);
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-toggle-prop", serde_json::json!({ "id": "snow", "enabled": enabled }));
                            }
                        }
                        "screen_refresh" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let keys = rebuild_screen_submenu(
                                    app,
                                    &menu_screen_submenu,
                                    &w,
                                    &menu_selected_monitor,
                                    &menu_monitor_items,
                                );
                                fit_window_to_selected_monitor(&w, &menu_selected_monitor);
                                let _ = w.emit("tray-monitor-changed", ());
                                let _ = w.emit(
                                    "tray-notify",
                                    format!("연결된 화면 {}개를 확인했어요!", keys.len()),
                                );
                            }
                        }
                        id if id.starts_with("screen_select_") => {
                            if let Ok(idx) = id.trim_start_matches("screen_select_").parse::<usize>()
                            {
                                let chosen_key = menu_monitor_items.lock().ok().and_then(|entries| {
                                    let key = entries.get(idx).map(|(k, _)| k.clone());
                                    if key.is_some() {
                                        for (i, (_, item)) in entries.iter().enumerate() {
                                            let _ = item.set_checked(i == idx);
                                        }
                                    }
                                    key
                                });

                                if let Some(key) = chosen_key {
                                    if let Ok(mut sel) = menu_selected_monitor.lock() {
                                        *sel = Some(key.clone());
                                    }
                                    update_settings(app, &menu_settings, |s| {
                                        s.selected_monitor = Some(key.clone());
                                    });
                                    if let Some(w) = app.get_webview_window("main") {
                                        let monitors = list_sorted_monitors(&w);
                                        if let Some(target) = monitors
                                            .iter()
                                            .find(|m| MonitorKey::from_monitor(m) == key)
                                        {
                                            let _ = w.show();
                                            let _ = w.emit("tray-visibility-changed", true);
                                            fit_window_to_monitor(&w, target);
                                            let _ = w.emit("tray-monitor-changed", ());
                                            let _ = w.emit(
                                                "tray-notify",
                                                format!("{}번 화면으로 이동했어요!", idx + 1),
                                            );
                                        } else {
                                            let _ = rebuild_screen_submenu(
                                                app,
                                                &menu_screen_submenu,
                                                &w,
                                                &menu_selected_monitor,
                                                &menu_monitor_items,
                                            );
                                            fit_window_to_selected_monitor(
                                                &w,
                                                &menu_selected_monitor,
                                            );
                                            let _ = w.emit("tray-monitor-changed", ());
                                        }
                                    }
                                }
                            }
                        }
                        "jump_all" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-jump-all", ());
                            }
                        }
                        "toggle_show" => {
                            if let Some(w) = app.get_webview_window("main") {
                                if w.is_visible().unwrap_or(true) {
                                    let _ = w.hide();
                                    let _ = w.emit("tray-visibility-changed", false);
                                } else {
                                    let _ = w.show();
                                    let _ = w.emit("tray-visibility-changed", true);
                                    fit_window_to_selected_monitor(&w, &menu_selected_monitor);
                                }
                            }
                        }
                        "toggle_pin" => {
                            let checked = pin_item.is_checked().unwrap_or(true);
                            update_settings(app, &menu_settings, |s| {
                                s.always_on_top = checked;
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.set_always_on_top(checked);
                            }
                        }
                        "toggle_click_through" => {
                            let checked = click_item.is_checked().unwrap_or(false);
                            tray_locked.store(checked, Ordering::Relaxed);
                            update_settings(app, &menu_settings, |s| {
                                s.click_through = checked;
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                if checked {
                                    let _ = w.set_ignore_cursor_events(true);
                                }
                            }
                        }
                        "toggle_power_saver" => {
                            let checked = power_saver_item.is_checked().unwrap_or(false);
                            update_settings(app, &menu_settings, |s| {
                                s.power_saver = checked;
                            });
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.emit("tray-power-saver", checked);
                                let msg = if checked {
                                    "절전 모드(30 FPS)가 켜졌어요!"
                                } else {
                                    "부드러운 모드(60 FPS)로 전환했어요!"
                                };
                                let _ = w.emit("tray-notify", msg.to_string());
                            }
                        }
                        "toggle_autostart" => {
                            let desired = autostart_item.is_checked().unwrap_or(true);
                            let autolaunch = app.autolaunch();

                            #[cfg(target_os = "macos")]
                            if desired
                                && std::env::current_exe()
                                    .map(|p| updater::is_macos_app_translocated(&p))
                                    .unwrap_or(false)
                            {
                                let actual = autolaunch.is_enabled().unwrap_or(false);
                                let _ = autostart_item.set_checked(actual);
                                if let Some(w) = app.get_webview_window("main") {
                                    let _ = w.emit(
                                        "tray-notify",
                                        "앱을 응용 프로그램 폴더로 옮긴 뒤 자동 실행을 켜주세요!"
                                            .to_string(),
                                    );
                                }
                                return;
                            }

                            let result = if desired {
                                autolaunch.enable()
                            } else {
                                autolaunch.disable()
                            };

                            match result {
                                Ok(()) => {
                                    update_settings(app, &menu_settings, |s| {
                                        s.autostart = desired;
                                    });
                                    if let Some(w) = app.get_webview_window("main") {
                                        let msg = if desired {
                                            "자동 실행이 켜졌어요!"
                                        } else {
                                            "자동 실행이 꺼졌어요!"
                                        };
                                        let _ = w.emit("tray-notify", msg.to_string());
                                    }
                                }
                                Err(err) => {
                                    eprintln!("Failed to toggle autostart: {err}");
                                    let actual = autolaunch.is_enabled().unwrap_or(!desired);
                                    let _ = autostart_item.set_checked(actual);
                                    if let Some(w) = app.get_webview_window("main") {
                                        let _ = w.emit("tray-notify", "자동 실행 설정 변경 실패 :(".to_string());
                                    }
                                }
                            }
                        }
                        "reset_pos" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.show();
                                let _ = w.emit("tray-visibility-changed", true);
                                let _ = rebuild_screen_submenu(
                                    app,
                                    &menu_screen_submenu,
                                    &w,
                                    &menu_selected_monitor,
                                    &menu_monitor_items,
                                );
                                fit_window_to_selected_monitor(&w, &menu_selected_monitor);
                                let _ = w.emit("tray-monitor-changed", ());
                            }
                        }
                        "check_update" => {
                            updater::check_and_apply_update(app.clone(), false);
                        }
                        "quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    }
                });

            #[cfg(not(target_os = "macos"))]
            {
                let tray_selected_monitor = selected_monitor.clone();
                tray_builder = tray_builder.on_tray_icon_event(move |tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            if !w.is_visible().unwrap_or(false) {
                                let _ = w.show();
                                let _ = w.emit("tray-visibility-changed", true);
                                fit_window_to_selected_monitor(&w, &tray_selected_monitor);
                            }
                        }
                    }
                });
            }

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            tray_builder.build(app)?;

            // Auto-check for updates silently 3 seconds after startup
            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                updater::check_and_apply_update(app_handle, true);
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running present widget");
}
