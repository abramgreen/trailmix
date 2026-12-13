mod dragout;
mod library;
mod media;
mod proc;
mod saved;
mod serve;
mod session;
mod tray;
mod updates;
mod watcher;

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use serde::Serialize;
use session::{Core, ItemView, SessionView};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_opener::OpenerExt;

type Shared<'a> = State<'a, Arc<Core>>;

struct Quitting(AtomicBool);
struct ForceClose(AtomicBool);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CloseRequest {
    quit: bool,
}

pub(crate) fn request_quit(app: &AppHandle) {
    if app.state::<Arc<Core>>().pending_save_count() > 0 {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            ensure_main_window(&handle);
            let _ = handle.emit("close-requested", CloseRequest { quit: true });
        });
        return;
    }
    app.state::<Quitting>().0.store(true, Ordering::SeqCst);
    app.state::<ForceClose>().0.store(true, Ordering::SeqCst);
    app.exit(0);
}

fn focus_window(w: &WebviewWindow) {
    let _ = w.unminimize();
    let _ = w.show();
    // Windows often refuses plain focus requests from background
    // apps; briefly going always-on-top gets around it.
    let _ = w.set_always_on_top(true);
    let _ = w.set_focus();
    let _ = w.set_always_on_top(false);
}

fn ensure_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        focus_window(&w);
        return;
    }
    let Some(cfg) = app.config().app.windows.iter().find(|w| w.label == "main").cloned() else {
        log::error!("missing 'main' window config");
        return;
    };
    app.state::<ForceClose>().0.store(false, Ordering::SeqCst);
    match WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.build()) {
        Ok(w) => focus_window(&w),
        Err(e) => log::error!("could not open main window: {e}"),
    }
}

/// Shows the main window, creating a fresh WebView2 window if it was closed
/// or TrailMix was started in `--background` mode.
pub(crate) fn open_main_window(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || ensure_main_window(&handle));
}

/// User-initiated open (tray click, tray menu, or relaunch): shows the window
/// and rediscovers any trail camera card that is still inserted.
pub(crate) fn open_main_window_and_rediscover(app: &AppHandle) {
    open_main_window(app);
    let core = app.state::<Arc<Core>>().inner().clone();
    std::thread::spawn(move || {
        core.rediscover_if_idle();
    });
}

#[tauri::command]
fn get_session(core: Shared) -> Option<SessionView> {
    core.snapshot()
}

#[tauri::command]
fn prioritize(core: Shared, session_id: u64, id: u32) {
    core.prioritize(session_id, id);
}

/// `ids: null` saves everything.
#[tauri::command]
fn save(core: Shared, session_id: u64, ids: Option<Vec<u32>>) -> Vec<ItemView> {
    core.request_save(session_id, ids)
}

#[tauri::command]
async fn save_original(core: Shared<'_>, session_id: u64, id: u32) -> Result<(), String> {
    core.save_original(session_id, id).await
}

#[tauri::command]
async fn erase_card(
    core: Shared<'_>,
    session_id: u64,
    force_cancel_saves: bool,
) -> Result<(), String> {
    core.erase(session_id, force_cancel_saves).await
}

#[tauri::command]
fn confirm_close(app: AppHandle, window: WebviewWindow, quit: bool) {
    if quit {
        app.state::<Quitting>().0.store(true, Ordering::SeqCst);
        app.state::<ForceClose>().0.store(true, Ordering::SeqCst);
        app.exit(0);
    } else {
        app.state::<ForceClose>().0.store(true, Ordering::SeqCst);
        let _ = window.close();
    }
}

#[tauri::command]
fn open_library(app: tauri::AppHandle, core: Shared) -> Result<(), String> {
    std::fs::create_dir_all(&core.library.dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(core.library.dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn show_file(app: tauri::AppHandle, path: PathBuf) -> Result<(), String> {
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Everything in the Saved Videos folder, newest first.
#[tauri::command]
async fn list_saved(saved: State<'_, Arc<saved::Saved>>) -> Result<Vec<saved::SavedItem>, String> {
    let saved = saved.inner().clone();
    tauri::async_runtime::spawn_blocking(move || saved.list()).await.map_err(|e| e.to_string())
}

/// Starts a native drag of real files, so they can be dropped on a
/// Facebook or YouTube upload box. Resolves once the drag is over.
#[tauri::command]
async fn drag_files(window: WebviewWindow, paths: Vec<PathBuf>) -> Result<bool, String> {
    let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            log::info!("drag out: {paths:?}");
            let _ = tx.send(dragout::start(hwnd, &paths));
        })
        .map_err(|e| e.to_string())?;
    let result = rx.await.map_err(|e| e.to_string())?;
    log::info!("drag out finished: {result:?}");
    result
}

/// Lets the window write to the app log (errors, media problems).
#[tauri::command]
fn log_from_window(level: String, message: String) {
    match level.as_str() {
        "error" => log::error!("[window] {message}"),
        "warn" => log::warn!("[window] {message}"),
        _ => log::info!("[window] {message}"),
    }
}

/// Development helper: treat any folder as a card.
#[tauri::command]
async fn open_test_folder(app: tauri::AppHandle, core: Shared<'_>) -> Result<(), String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |p| {
        let _ = tx.send(p);
    });
    let Some(path) = rx.await.ok().flatten() else { return Ok(()) };
    let path = path.into_path().map_err(|e| e.to_string())?;
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.start(path, 0, true))
        .await
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_in_background = std::env::args().any(|a| a == "--background");

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if !argv.iter().any(|a| a == "--background") {
                open_main_window_and_rediscover(app);
            }
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .clear_targets()
                .level(log::LevelFilter::Info)
                .target(tauri_plugin_log::Target::new(
                    tauri_plugin_log::TargetKind::LogDir { file_name: Some("trailmix".into()) },
                ))
                .target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout))
                .max_file_size(5_000_000)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("media", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let roots = app.state::<serve::Roots>();
                responder.respond(serve::handle(&roots, &request));
            });
        })
        .setup(move |app| {
            if app.config().plugins.0.contains_key("updater") {
                app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            }
            app.manage(updates::Pending::default());
            app.manage(Quitting(AtomicBool::new(false)));
            app.manage(ForceClose(AtomicBool::new(false)));
            let paths = app.path();
            let tools = media::Tools::locate(paths.resource_dir().ok());
            log::info!("ffmpeg: {}", tools.ffmpeg.display());
            let library_dir = paths
                .video_dir()
                .or_else(|_| paths.home_dir().map(|h| h.join("Videos")))?
                .join("Trail Cam");
            let library = library::Library::open(library_dir.clone(), paths.app_data_dir()?.join("saved.json"));
            let cache_root = paths.app_local_data_dir()?.join("cache");
            // Kept between runs, unlike the cache.
            let thumbs_dir = paths.app_local_data_dir()?.join("thumbs");
            let saved = saved::Saved::new(app.handle().clone(), tools.clone(), library_dir.clone(), thumbs_dir.clone());

            let core = Core::new(app.handle().clone(), tools, library, cache_root.clone());
            app.manage(serve::Roots::new(&[&cache_root, &library_dir, &thumbs_dir]));
            app.manage(core.clone());
            app.manage(saved);

            tray::setup(app.handle())?;

            if !start_in_background {
                ensure_main_window(app.handle());
            } else {
                log::info!("started in background mode (system tray)");
            }

            // Development shortcut: TRAILMIX_TEST_CARD=<folder> acts like a card.
            if let Ok(folder) = std::env::var("TRAILMIX_TEST_CARD") {
                let core = core.clone();
                std::thread::spawn(move || core.start_test_folder(folder.into()));
            }
            watcher::spawn(core);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let force = window.state::<ForceClose>().0.swap(false, Ordering::SeqCst);
                    let quitting = window.state::<Quitting>().0.load(Ordering::SeqCst);
                    if !force
                        && !quitting
                        && window.state::<Arc<Core>>().pending_save_count() > 0
                    {
                        api.prevent_close();
                        let _ = window.emit("close-requested", CloseRequest { quit: false });
                    }
                }
                WindowEvent::Destroyed => {
                    window.state::<Arc<Core>>().close_session();
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            updates::check_update,
            updates::install_update,
            get_session,
            prioritize,
            save,
            save_original,
            erase_card,
            confirm_close,
            open_library,
            list_saved,
            show_file,
            drag_files,
            open_test_folder,
            log_from_window,
        ])
        .build(tauri::generate_context!())
        .expect("error while building TrailMix");

    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            if !app.state::<Quitting>().0.load(Ordering::SeqCst) {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            app.state::<Arc<Core>>().shutdown();
        }
        _ => {}
    });
}
