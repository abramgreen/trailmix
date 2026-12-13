//! Notices trail camera cards: removable drives with a DCIM folder.
//! Polls every 2 seconds and hands the current list to the session core.

use std::{path::PathBuf, sync::Arc, thread, time::Duration};

use crate::session::Core;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    pub root: PathBuf,
    pub serial: u32,
}

pub fn spawn(core: Arc<Core>) {
    thread::Builder::new()
        .name("card-watcher".into())
        .spawn(move || {
            suppress_no_disk_dialogs();
            let mut previous: Vec<Drive> = vec![];
            loop {
                let current = card_drives();
                let added: Vec<Drive> =
                    current.iter().filter(|d| !previous.contains(d)).cloned().collect();
                core.drives_changed(&current, &added);
                previous = current;
                thread::sleep(Duration::from_secs(2));
            }
        })
        .expect("spawn card watcher");
}

#[cfg(windows)]
fn suppress_no_disk_dialogs() {
    use windows::Win32::System::Diagnostics::Debug::{
        SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX,
    };
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
    }
}

#[cfg(not(windows))]
fn suppress_no_disk_dialogs() {}

#[cfg(windows)]
pub fn volume_serial(root: &std::path::Path) -> Option<u32> {
    use windows::{
        core::PCWSTR,
        Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeInformationW},
    };
    const DRIVE_REMOVABLE: u32 = 2;

    let mut root_str = root.to_string_lossy().into_owned();
    if !root_str.ends_with('\\') {
        root_str.push('\\');
    }
    let wide: Vec<u16> = root_str.encode_utf16().chain(Some(0)).collect();
    if unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } != DRIVE_REMOVABLE {
        return None;
    }
    let mut serial = 0u32;
    let ok = unsafe {
        GetVolumeInformationW(PCWSTR(wide.as_ptr()), None, Some(&mut serial), None, None, None)
    };
    ok.ok().map(|_| serial)
}

#[cfg(not(windows))]
pub fn volume_serial(_root: &std::path::Path) -> Option<u32> {
    None
}

#[cfg(windows)]
pub fn card_drives() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;

    let mask = unsafe { GetLogicalDrives() };
    let mut out = vec![];
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = PathBuf::from(format!("{letter}:\\"));
        let Some(serial) = volume_serial(&root) else {
            continue; // not removable or empty card slot
        };
        if root.join("DCIM").is_dir() {
            out.push(Drive { root, serial });
        }
    }
    out
}

#[cfg(not(windows))]
pub fn card_drives() -> Vec<Drive> {
    vec![]
}
