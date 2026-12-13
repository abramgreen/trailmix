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
pub fn card_drives() -> Vec<Drive> {
    use windows::{
        core::PCWSTR,
        Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW},
    };
    const DRIVE_REMOVABLE: u32 = 2;

    let mask = unsafe { GetLogicalDrives() };
    let mut out = vec![];
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
        if unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } != DRIVE_REMOVABLE {
            continue;
        }
        let mut serial = 0u32;
        let ok = unsafe {
            GetVolumeInformationW(PCWSTR(wide.as_ptr()), None, Some(&mut serial), None, None, None)
        };
        if ok.is_err() {
            continue; // empty card slot
        }
        let root = PathBuf::from(root);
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
