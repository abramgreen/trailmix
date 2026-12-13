//! System tray icon, menu, and per-user Windows sign-in autostart toggle.

use std::sync::Arc;

use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};
use tauri_plugin_opener::OpenerExt;

use crate::{open_main_window_and_rediscover, request_quit, session::Core};

const ID_OPEN: &str = "open";
const ID_LIBRARY: &str = "library";
const ID_AUTOSTART: &str = "autostart";
const ID_QUIT: &str = "quit";

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, ID_OPEN, "Open TrailMix", true, None::<&str>)?;
    let library = MenuItem::with_id(app, ID_LIBRARY, "Open Saved Folder", true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        ID_AUTOSTART,
        "Start automatically at sign-in",
        true,
        autostart_enabled(),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, ID_QUIT, "Quit TrailMix", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(app, &[&open, &library, &sep1, &autostart, &sep2, &quit])?;
    let autostart_item = autostart.clone();

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("TrailMix")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            ID_OPEN => open_main_window_and_rediscover(app),
            ID_LIBRARY => {
                let core = app.state::<Arc<Core>>();
                let _ = std::fs::create_dir_all(&core.library.dir);
                let _ = app
                    .opener()
                    .open_path(core.library.dir.to_string_lossy(), None::<&str>);
            }
            ID_AUTOSTART => {
                let want = autostart_item.is_checked().unwrap_or(false);
                if let Err(e) = set_autostart(want) {
                    log::error!("autostart toggle failed: {e}");
                    let _ = autostart_item.set_checked(autostart_enabled());
                } else {
                    log::info!("autostart set to {want}");
                }
            }
            ID_QUIT => request_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                open_main_window_and_rediscover(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

#[cfg(windows)]
const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "TrailMix";

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ},
    };
    let subkey = wide(RUN_SUBKEY);
    let value = wide(RUN_VALUE);
    let mut size = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    status.is_ok() && size > 2
}

#[cfg(windows)]
pub fn set_autostart(enable: bool) -> Result<(), String> {
    use windows::{
        core::PCWSTR,
        Win32::Foundation::ERROR_FILE_NOT_FOUND,
        Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        },
    };
    let subkey = wide(RUN_SUBKEY);
    let value = wide(RUN_VALUE);
    let mut key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if status.is_err() {
        return Err(format!("could not open Run key: {:?}", status));
    }

    let result = if enable {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let cmd = format!("\"{}\" --background", exe.display());
        let data = wide(&cmd);
        let bytes = unsafe {
            std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * std::mem::size_of::<u16>())
        };
        let s = unsafe { RegSetValueExW(key, PCWSTR(value.as_ptr()), None, REG_SZ, Some(bytes)) };
        if s.is_ok() { Ok(()) } else { Err(format!("could not set Run value: {:?}", s)) }
    } else {
        let s = unsafe { RegDeleteValueW(key, PCWSTR(value.as_ptr())) };
        if s.is_ok() || s == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!("could not remove Run value: {:?}", s))
        }
    };

    unsafe {
        let _ = RegCloseKey(key);
    }
    result
}

#[cfg(not(windows))]
pub fn autostart_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_autostart(_enable: bool) -> Result<(), String> {
    Ok(())
}
