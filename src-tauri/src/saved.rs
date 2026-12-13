//! Browsing what's already in the library folder (Videos\Trail Cam).
//!
//! The folder is the source of truth: anything Dad adds, moves or deletes in
//! Explorer shows up on the next listing. Thumbnails and lengths are kept in
//! a folder that survives restarts, keyed by path + size + date, so each file
//! is only looked at once.

use std::{
    collections::{hash_map::DefaultHasher, HashMap, VecDeque},
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::SystemTime,
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::{
    media::{self, Tools},
    session::{Kind, PHOTO_EXTS, VIDEO_EXTS},
};

const THUMB_WORKERS: usize = 3;
/// Video files the window can play as they are.
const PLAYABLE_VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov"];

#[derive(Serialize, Deserialize, Clone, Copy, Default)]
struct Meta {
    duration: Option<f64>,
    /// ffmpeg couldn't make a picture; don't try again.
    failed: bool,
}

/// Same shape as a card item, so the window can show both the same way.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SavedItem {
    kind: Kind,
    name: String,
    taken: i64,
    file: String,
    thumb: Option<String>,
    duration: Option<f64>,
    playable: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ThumbDone {
    file: String,
    thumb: Option<String>,
    duration: Option<f64>,
}

struct Job {
    file: PathBuf,
    kind: Kind,
    key: String,
}

pub struct Saved {
    app: AppHandle,
    tools: Tools,
    dir: PathBuf,
    thumbs: PathBuf,
    index_path: PathBuf,
    meta: Mutex<HashMap<String, Meta>>,
    /// Bumped by each listing; older thumbnail runs stop when they see it.
    generation: AtomicU64,
}

impl Saved {
    pub fn new(app: AppHandle, tools: Tools, dir: PathBuf, thumbs: PathBuf) -> Arc<Self> {
        let _ = fs::create_dir_all(&thumbs);
        let index_path = thumbs.join("index.json");
        let meta = fs::read(&index_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Arc::new(Self {
            app,
            tools,
            dir,
            thumbs,
            index_path,
            meta: Mutex::new(meta),
            generation: AtomicU64::new(0),
        })
    }

    fn thumb_path(&self, key: &str) -> PathBuf {
        self.thumbs.join(format!("{key}.jpg"))
    }

    /// Everything in the library, newest first. Starts making any missing
    /// thumbnails in the background; each one arrives as a `savedThumb` event.
    pub fn list(self: &Arc<Self>) -> Vec<SavedItem> {
        let found = walk(&self.dir);
        let mut jobs = VecDeque::new();
        let items = {
            let meta = self.meta.lock().unwrap();
            found
                .into_iter()
                .map(|f| {
                    let key = key_of(&f.path, f.size, f.modified);
                    let m = meta.get(&key).copied();
                    let thumb = self.thumb_path(&key);
                    let has_thumb = m.is_some() && thumb.is_file();
                    if !has_thumb && !m.is_some_and(|m| m.failed) {
                        jobs.push_back(Job { file: f.path.clone(), kind: f.kind, key });
                    }
                    let ext = f.path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                    SavedItem {
                        kind: f.kind,
                        name: f.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                        taken: millis(f.modified),
                        file: f.path.to_string_lossy().into_owned(),
                        thumb: has_thumb.then(|| thumb.to_string_lossy().into_owned()),
                        duration: m.and_then(|m| m.duration),
                        playable: f.kind == Kind::Photo || PLAYABLE_VIDEO_EXTS.contains(&ext.as_str()),
                    }
                })
                .collect()
        };
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if !jobs.is_empty() {
            log::info!("saved: {} thumbnails to make", jobs.len());
            let queue = Arc::new(Mutex::new(jobs));
            for _ in 0..THUMB_WORKERS {
                tauri::async_runtime::spawn(self.clone().thumb_worker(generation, queue.clone()));
            }
        }
        items
    }

    async fn thumb_worker(self: Arc<Self>, generation: u64, queue: Arc<Mutex<VecDeque<Job>>>) {
        loop {
            if self.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            let Some(job) = queue.lock().unwrap().pop_front() else {
                self.write_index();
                return;
            };
            let duration = if job.kind == Kind::Video {
                media::probe(&self.tools, &job.file).await.ok().and_then(|p| p.duration)
            } else {
                None
            };
            let thumb = self.thumb_path(&job.key);
            let ok = match media::thumbnail(&self.tools, &job.file, &thumb, duration).await {
                Ok(()) => true,
                Err(e) => {
                    log::warn!("saved: no thumbnail for {}: {e}", job.file.display());
                    false
                }
            };
            self.meta.lock().unwrap().insert(job.key, Meta { duration, failed: !ok });
            let _ = self.app.emit(
                "savedThumb",
                ThumbDone {
                    file: job.file.to_string_lossy().into_owned(),
                    thumb: ok.then(|| thumb.to_string_lossy().into_owned()),
                    duration,
                },
            );
        }
    }

    fn write_index(&self) {
        let bytes = {
            let meta = self.meta.lock().unwrap();
            serde_json::to_vec(&*meta)
        };
        let Ok(bytes) = bytes else { return };
        let tmp = self.index_path.with_extension("json.tmp");
        if fs::write(&tmp, bytes).is_ok() {
            let _ = fs::rename(&tmp, &self.index_path);
        }
    }
}

struct Found {
    path: PathBuf,
    kind: Kind,
    size: u64,
    modified: SystemTime,
}

fn walk(root: &Path) -> Vec<Found> {
    let mut out = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            let kind = if VIDEO_EXTS.contains(&ext.as_str()) {
                Kind::Video
            } else if PHOTO_EXTS.contains(&ext.as_str()) {
                Kind::Photo
            } else {
                continue;
            };
            out.push(Found {
                path,
                kind,
                size: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.path.cmp(&a.path)));
    out
}

fn key_of(path: &Path, size: u64, modified: SystemTime) -> String {
    let mut h = DefaultHasher::new();
    path.to_string_lossy().to_lowercase().hash(&mut h);
    size.hash(&mut h);
    millis(modified).hash(&mut h);
    format!("{:016x}", h.finish())
}

fn millis(t: SystemTime) -> i64 {
    t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk_finds_media_newest_first() {
        let dir = std::env::temp_dir().join(format!("trailmix-saved-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("2026/2026-12-10")).unwrap();
        let old = dir.join("2026/2026-12-10/a.mp4");
        let new = dir.join("2026/2026-12-10/b.JPG");
        fs::write(&old, b"x").unwrap();
        fs::write(&new, b"x").unwrap();
        fs::write(dir.join("2026/notes.txt"), b"x").unwrap();
        fs::write(dir.join("2026/b.part"), b"x").unwrap();
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        fs::File::options().write(true).open(&old).unwrap().set_modified(t).unwrap();

        let found = walk(&dir);
        let names: Vec<_> = found.iter().map(|f| f.path.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["b.JPG", "a.mp4"]);
        assert_eq!(found[0].kind, Kind::Photo);
        assert_eq!(found[1].kind, Kind::Video);
        let _ = fs::remove_dir_all(&dir);
    }
}
