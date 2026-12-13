//! Drag files out of the window into other apps (a browser upload box,
//! Explorer, ...). Uses the shell's own data object, exactly like dragging
//! from Explorer, so browsers receive real files and Windows draws the
//! thumbnail drag image for us.

use std::path::PathBuf;

#[cfg(windows)]
pub fn start(hwnd: isize, paths: &[PathBuf]) -> Result<bool, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::HWND,
            System::{
                Com::IDataObject,
                Ole::{OleInitialize, DROPEFFECT_COPY, DROPEFFECT_NONE},
            },
            UI::Shell::{
                BHID_DataObject, Common::ITEMIDLIST, ILCreateFromPathW, ILFree,
                SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
            },
        },
    };

    if paths.is_empty() {
        return Ok(false);
    }
    unsafe {
        // Already initialized on the UI thread by the windowing layer;
        // calling again is harmless (returns S_FALSE).
        let _ = OleInitialize(None);

        let mut pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
        for path in paths {
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            let pidl = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
            if pidl.is_null() {
                pidls.iter().for_each(|p| ILFree(Some(*p)));
                return Err(format!("file not found: {}", path.display()));
            }
            pidls.push(pidl);
        }
        let result = (|| {
            let items = SHCreateShellItemArrayFromIDLists(&pidls)?;
            let data: IDataObject = items.BindToHandler(None, &BHID_DataObject)?;
            SHDoDragDrop(Some(HWND(hwnd as _)), &data, None, DROPEFFECT_COPY)
        })();
        pidls.iter().for_each(|p| ILFree(Some(*p)));
        let effect = result.map_err(|e| e.to_string())?;
        Ok(effect != DROPEFFECT_NONE)
    }
}

#[cfg(not(windows))]
pub fn start(_hwnd: isize, _paths: &[PathBuf]) -> Result<bool, String> {
    Err("dragging out is only supported on Windows".into())
}
