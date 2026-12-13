//! Where saved videos go (Videos\Trail Cam\YYYY\YYYY-MM-DD\...) and the
//! index that remembers which card files were already saved.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

use chrono::{DateTime, Local};

pub struct Library {
    pub dir: PathBuf,
    index_path: PathBuf,
    index: Mutex<HashMap<String, PathBuf>>,
}

impl Library {
    pub fn open(dir: PathBuf, index_path: PathBuf) -> Self {
        let index = fs::read(&index_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self { dir, index_path, index: Mutex::new(index) }
    }

    /// Shown to Dad, e.g. "Videos › Trail Cam".
    pub fn display_name(&self) -> String {
        let mut parts: Vec<String> = self
            .dir
            .components()
            .rev()
            .take(2)
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        parts.reverse();
        parts.join(" › ")
    }

    pub fn key(serial: u32, rel: &Path, size: u64, modified: SystemTime) -> String {
        let secs = modified
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("{serial:08X}|{}|{size}|{secs}", rel.to_string_lossy().to_lowercase())
    }

    /// The saved copy of a card file, if it was saved before and still exists.
    pub fn saved_copy(&self, key: &str) -> Option<PathBuf> {
        let index = self.index.lock().unwrap();
        index.get(key).filter(|p| p.is_file()).cloned()
    }

    pub fn remember(&self, key: String, dest: PathBuf) {
        let mut index = self.index.lock().unwrap();
        index.insert(key, dest);
        if let Some(parent) = self.index_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = self.index_path.with_extension("json.tmp");
        if let Ok(bytes) = serde_json::to_vec_pretty(&*index) {
            if fs::write(&tmp, bytes).is_ok() {
                let _ = fs::rename(&tmp, &self.index_path);
            }
        }
    }

    /// Picks a free destination path for a file recorded at `taken`.
    pub fn destination(&self, taken: SystemTime, ext: &str) -> PathBuf {
        let t: DateTime<Local> = taken.into();
        let folder = self.dir.join(t.format("%Y").to_string()).join(t.format("%Y-%m-%d").to_string());
        let stem = t.format("%Y-%m-%d %H.%M.%S").to_string();
        let mut path = folder.join(format!("{stem}.{ext}"));
        let mut n = 2;
        while path.exists() {
            path = folder.join(format!("{stem} ({n}).{ext}"));
            n += 1;
        }
        path
    }
}

/// Puts `src` at `dest`: a hard link when possible (instant, no extra space,
/// and the cache copy keeps playing), otherwise a copy. Keeps the original
/// recording time so Explorer and Photos sort correctly.
pub fn place(src: &Path, dest: &Path, taken: SystemTime) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::hard_link(src, dest).is_err() {
        let tmp = dest.with_extension("part");
        fs::copy(src, &tmp)?;
        fs::rename(&tmp, dest)?;
    }
    let file = fs::OpenOptions::new().write(true).open(dest)?;
    file.set_modified(taken)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_name_uses_last_two_parts() {
        let lib = Library::open(PathBuf::from(r"C:\Users\Dad\Videos\Trail Cam"), PathBuf::from("x"));
        assert_eq!(lib.display_name(), "Videos › Trail Cam");
    }

    #[test]
    fn key_ignores_case() {
        let t = SystemTime::UNIX_EPOCH;
        assert_eq!(
            Library::key(1, Path::new(r"DCIM\100MEDIA\A.AVI"), 5, t),
            Library::key(1, Path::new(r"dcim\100media\a.avi"), 5, t)
        );
    }
}
