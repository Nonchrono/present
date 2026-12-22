mod updater;

use serde::Deserialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
#[cfg(not(target_os = "macos"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconEvent};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::TrayIconBuilder,
    Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewWindow,
};

#[derive(Debug, Clone, Deserialize)]
struct HitRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

struct AppState {
    hit_rects: Arc<Mutex<Vec<HitRect>>>,
    is_dragging: Arc<AtomicBool>,
}

fn fit_window_to_screen(window: &WebviewWindow) {
    let monitor = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());

    if let Some(monitor) = monitor {
        // Use work_area() so the overlay excludes the macOS Dock & Menu Bar and Windows Taskbar!
        // Characters walking along the bottom of the window will sit cleanly right above the Dock.
        let work = monitor.work_area();
        let scale = monitor.scale_factor();
        let x = work.position.x as f64 / scale;
        let y = work.position.y as f64 / scale;
        let w = (work.size.width as f64 / scale).max(320.0);
        let h = (work.size.height as f64 / scale).max(200.0);

        let _ = window.set_position(LogicalPosition::new(x, y));
        let _ = window.set_size(LogicalSize::new(w, h));
    }
}

#[tauri::command]
fn update_hit_rects(state: State<'_, AppState>, rects: Vec<HitRect>, dragging: bool) {
    state.is_dragging.store(dragging, Ordering::Relaxed);
    if let Ok(mut guard) = state.hit_rects.lock() {
        *guard = rects;
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let hit_rects = Arc::new(Mutex::new(Vec::<HitRect>::new()));
    let locked_click_through = Arc::new(AtomicBool::new(false));
    let is_dragging = Arc::new(AtomicBool::new(false));

    let state = AppState {
        hit_rects: hit_rects.clone(),
        is_dragging: is_dragging.clone(),
    };

    let poll_rects = hit_rects.clone();
    let poll_locked = locked_click_through.clone();
    let poll_dragging = is_dragging.clone();
    let tray_locked = locked_click_through.clone();

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![update_hit_rects])
        .setup(move |app| {
            // On macOS, run as an Accessory app so it lives cleanly in the menu bar without cluttering the Dock
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            if let Some(window) = app.get_webview_window("main") {
                fit_window_to_screen(&window);
                let _ = window.set_ignore_cursor_events(true);

                // Background cursor hit-testing loop:
                // Only capture mouse events when cursor hovers over a character, tree, or gift box!
                let win_for_poll = window.clone();
                std::thread::spawn(move || {
                    let mut currently_ignoring = true;
                    loop {
                        std::thread::sleep(Duration::from_millis(32));

                        if !win_for_poll.is_visible().unwrap_or(false) {
                            continue;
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
                            let lx = (cursor.x - win_pos.x as f64) / scale;
                            let ly = (cursor.y - win_pos.y as f64) / scale;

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

            // --- Right-click menu on the `present` tray icon ---
            let char_chiikawa = CheckMenuItem::with_id(app, "char_chiikawa", "치이카와", true, true, None::<&str>)?;
            let char_hachiware = CheckMenuItem::with_id(app, "char_hachiware", "하치와레", true, true, None::<&str>)?;
            let char_usagi = CheckMenuItem::with_id(app, "char_usagi", "우사기", true, true, None::<&str>)?;
            let char_shisa = CheckMenuItem::with_id(app, "char_shisa", "시사", true, true, None::<&str>)?;
            let char_momonga = CheckMenuItem::with_id(app, "char_momonga", "모몽가", true, true, None::<&str>)?;
            let char_kani = CheckMenuItem::with_id(app, "char_kani", "카니", true, true, None::<&str>)?;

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
                ],
            )?;

            let prop_tree = CheckMenuItem::with_id(app, "prop_tree", "크리스마스 트리", true, true, None::<&str>)?;
            let prop_gifts = CheckMenuItem::with_id(app, "prop_gifts", "선물 상자", true, true, None::<&str>)?;
            let prop_snow = CheckMenuItem::with_id(app, "prop_snow", "눈 내리기", true, true, None::<&str>)?;

            let prop_submenu = Submenu::with_items(
                app,
                "장식 선택",
                true,
                &[&prop_tree, &prop_gifts, &prop_snow],
            )?;

            let sep1 = PredefinedMenuItem::separator(app)?;
            let jump_all = MenuItem::with_id(app, "jump_all", "다 같이 점프!", true, None::<&str>)?;
            let toggle_pin = CheckMenuItem::with_id(app, "toggle_pin", "항상 위에 고정", true, false, None::<&str>)?;
            let toggle_click_through = CheckMenuItem::with_id(
                app,
                "toggle_click_through",
                "클릭 통과 모드 (잠금)",
                true,
                false,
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
                    &sep1,
                    &jump_all,
                    &toggle_pin,
                    &toggle_click_through,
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
                    &sep1,
                    &jump_all,
                    &toggle_pin,
                    &toggle_click_through,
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
            let p_tree = prop_tree.clone();
            let p_gifts = prop_gifts.clone();
            let p_snow = prop_snow.clone();
            let pin_item = toggle_pin.clone();
            let click_item = toggle_click_through.clone();

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("선물 (present)")
                .show_menu_on_left_click(cfg!(target_os = "macos"))
                .on_menu_event(move |app, event| {
                    let id = event.id.as_ref();
                    match id {
                        "char_chiikawa" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = c_chiikawa.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "chiikawa", "enabled": enabled }));
                            }
                        }
                        "char_hachiware" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = c_hachiware.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "hachiware", "enabled": enabled }));
                            }
                        }
                        "char_usagi" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = c_usagi.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "usagi", "enabled": enabled }));
                            }
                        }
                        "char_shisa" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = c_shisa.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "shisa", "enabled": enabled }));
                            }
                        }
                        "char_momonga" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = c_momonga.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "momonga", "enabled": enabled }));
                            }
                        }
                        "char_kani" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = c_kani.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-char", serde_json::json!({ "id": "kani", "enabled": enabled }));
                            }
                        }
                        "prop_tree" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = p_tree.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-prop", serde_json::json!({ "id": "tree", "enabled": enabled }));
                            }
                        }
                        "prop_gifts" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = p_gifts.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-prop", serde_json::json!({ "id": "gifts", "enabled": enabled }));
                            }
                        }
                        "prop_snow" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let enabled = p_snow.is_checked().unwrap_or(true);
                                let _ = w.emit("tray-toggle-prop", serde_json::json!({ "id": "snow", "enabled": enabled }));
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
                                } else {
                                    let _ = w.show();
                                    fit_window_to_screen(&w);
                                }
                            }
                        }
                        "toggle_pin" => {
                            let checked = pin_item.is_checked().unwrap_or(true);
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.set_always_on_top(checked);
                            }
                        }
                        "toggle_click_through" => {
                            let checked = click_item.is_checked().unwrap_or(false);
                            tray_locked.store(checked, Ordering::Relaxed);
                            if let Some(w) = app.get_webview_window("main") {
                                if checked {
                                    let _ = w.set_ignore_cursor_events(true);
                                }
                            }
                        }
                        "reset_pos" => {
                            if let Some(w) = app.get_webview_window("main") {
                                let _ = w.show();
                                fit_window_to_screen(&w);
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
                tray_builder = tray_builder.on_tray_icon_event(|tray, event| {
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
                                fit_window_to_screen(&w);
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
