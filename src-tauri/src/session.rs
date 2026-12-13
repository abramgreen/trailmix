//! One card = one session. Scans the card, then two kinds of workers run:
//!
//! - check workers (×4): ffprobe + thumbnail for each file, newest first
//! - ready workers (×2): copy/remux/encode each file into a playable MP4 in
//!   the cache. Two at once roughly halves the time: one ffmpeg can't keep
//!   both the CPU (MJPEG decode) and the GPU encoder busy.
//!
//! Every change is pushed to the window as an `item` or `session` event.

use std::{
    collections::HashSet,
    fs,
    future::Future,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant, SystemTime},
};

use chrono::{DateTime, Local};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::{watch, Notify};

use crate::{
    library::{self, Library},
    media::{self, Encoder, Recipe, RunError, Tools},
    watcher::{self, Drive},
};

const CHECK_WORKERS: usize = 4;
const READY_WORKERS: usize = 2;
const DEFAULT_ERASE_DELAY: Duration = Duration::from_millis(600);
pub(crate) const VIDEO_EXTS: &[&str] = &["avi", "mp4", "mov", "m4v", "mkv", "mts", "3gp", "wmv"];
pub(crate) const PHOTO_EXTS: &[&str] = &["jpg", "jpeg"];

#[cfg(not(test))]
fn spawn_task<F>(future: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    tauri::async_runtime::spawn(future);
}

#[cfg(test)]
fn spawn_task<F>(future: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(future);
}

pub(crate) trait Host: Send + Sync + 'static {
    fn emit_session(&self, view: Option<SessionView>);
    fn emit_item(&self, view: ItemView);
    fn emit_notice(&self, notice: Notice);
    fn bring_to_front(&self);
    fn list_drives(&self) -> Vec<Drive>;
    fn volume_serial(&self, root: &Path) -> Option<u32>;
}

struct TauriHost {
    app: AppHandle,
}

impl Host for TauriHost {
    fn emit_session(&self, view: Option<SessionView>) {
        let _ = self.app.emit("session", view);
    }

    fn emit_item(&self, view: ItemView) {
        let _ = self.app.emit("item", view);
    }

    fn emit_notice(&self, notice: Notice) {
        let _ = self.app.emit("notice", notice);
    }

    fn bring_to_front(&self) {
        crate::open_main_window(&self.app);
    }

    fn list_drives(&self) -> Vec<Drive> {
        watcher::card_drives()
    }

    fn volume_serial(&self, root: &Path) -> Option<u32> {
        watcher::volume_serial(root)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Video,
    Photo,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    /// Seen on the card, nothing known yet (grey box).
    Found,
    /// Being probed / thumbnailed.
    Checking,
    /// Has a picture, waiting its turn (dim).
    Waiting,
    /// Being made playable (dim + progress).
    Working,
    /// Playable and draggable (bright).
    Ready,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Problem {
    Damaged,
    Empty,
    Failed,
}

pub struct Item {
    id: u32,
    kind: Kind,
    rel: PathBuf,
    ext: String,
    modified: SystemTime,
    size: u64,
    key: String,
    stage: Stage,
    progress: f32,
    thumb: Option<PathBuf>,
    file: Option<PathBuf>,
    duration: Option<f64>,
    problem: Option<Problem>,
    recipe: Option<Recipe>,
    saved_to: Option<PathBuf>,
    save_wanted: bool,
    saving: bool,
    order: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub id: u32,
    pub kind: Kind,
    pub name: String,
    pub taken: i64,
    pub stage: Stage,
    pub progress: f32,
    pub thumb: Option<String>,
    pub file: Option<String>,
    pub duration: Option<f64>,
    pub problem: Option<Problem>,
    pub saved_to: Option<String>,
    pub save_wanted: bool,
}

impl Item {
    /// True while a save is queued (including waiting on conversion) or actively writing
    /// (including saving an original file off the card).
    fn is_save_pending(&self) -> bool {
        if self.saved_to.is_some() {
            return false;
        }
        self.saving || (self.save_wanted && self.stage != Stage::Failed)
    }

    fn view(&self) -> ItemView {
        let path = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned());
        ItemView {
            id: self.id,
            kind: self.kind,
            name: self.rel.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            taken: self
                .modified
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
            stage: self.stage,
            progress: self.progress,
            thumb: path(&self.thumb),
            file: path(&self.file),
            duration: self.duration,
            problem: self.problem,
            saved_to: path(&self.saved_to),
            save_wanted: self.is_save_pending(),
        }
    }

    /// Nice file name for the playable copy, e.g. "2026-12-10 06.42.13.mp4".
    /// Browsers upload it under this name.
    fn output_name(&self) -> String {
        let t: DateTime<Local> = self.modified.into();
        let ext = if self.kind == Kind::Video { "mp4" } else { &self.ext };
        format!("{}.{ext}", t.format("%Y-%m-%d %H.%M.%S"))
    }
}

pub struct Session {
    id: u64,
    root: PathBuf,
    serial: u32,
    from_folder: bool,
    present: bool,
    erasing: bool,
    erased: bool,
    items: Vec<Item>,
    cache: PathBuf,
    cancel: watch::Sender<bool>,
    next_order: i64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub id: u64,
    pub present: bool,
    pub erased: bool,
    pub from_folder: bool,
    pub library_name: String,
    pub items: Vec<ItemView>,
}

impl Session {
    fn item(&mut self, id: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    fn pending_save_count(&self) -> usize {
        self.items.iter().filter(|i| i.is_save_pending()).count()
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Notice {
    SaveFailed,
}

pub struct Core {
    host: Arc<dyn Host>,
    tools: Tools,
    pub library: Library,
    cache_root: PathBuf,
    session: Mutex<Option<Session>>,
    active_session_id: AtomicU64,
    notify: Notify,
    save_lock: tokio::sync::Mutex<()>,
    next_id: AtomicU64,
    encoder: tokio::sync::OnceCell<Encoder>,
    erase_delay: Duration,
}

enum Pick<T> {
    Job(T),
    Idle,
    Stop,
}

enum CheckError {
    Cancelled,
    Problem(Problem),
}

impl Core {
    pub fn new(app: AppHandle, tools: Tools, library: Library, cache_root: PathBuf) -> Arc<Self> {
        Self::with_host(Arc::new(TauriHost { app }), tools, library, cache_root, DEFAULT_ERASE_DELAY)
    }

    pub(crate) fn with_host(
        host: Arc<dyn Host>,
        tools: Tools,
        library: Library,
        cache_root: PathBuf,
        erase_delay: Duration,
    ) -> Arc<Self> {
        // Anything left here is from a previous run (or a crash).
        let _ = fs::remove_dir_all(&cache_root);
        let _ = fs::create_dir_all(&cache_root);
        Arc::new(Self {
            host,
            tools,
            library,
            cache_root,
            session: Mutex::new(None),
            active_session_id: AtomicU64::new(0),
            notify: Notify::new(),
            save_lock: tokio::sync::Mutex::new(()),
            next_id: AtomicU64::new(1),
            encoder: tokio::sync::OnceCell::new(),
            erase_delay,
        })
    }

    async fn encoder(&self) -> Encoder {
        *self.encoder.get_or_init(|| media::pick_encoder(&self.tools, &self.cache_root)).await
    }

    fn lock(&self) -> MutexGuard<'_, Option<Session>> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn view_of(&self, s: &Option<Session>) -> Option<SessionView> {
        s.as_ref().map(|s| SessionView {
            id: s.id,
            present: s.present,
            erased: s.erased,
            from_folder: s.from_folder,
            library_name: self.library.display_name(),
            items: s.items.iter().map(Item::view).collect(),
        })
    }

    pub fn snapshot(&self) -> Option<SessionView> {
        self.view_of(&self.lock())
    }

    pub fn pending_save_count(&self) -> usize {
        self.lock().as_ref().map_or(0, Session::pending_save_count)
    }

    fn emit_session(&self, guard: &Option<Session>) {
        self.host.emit_session(self.view_of(guard));
    }

    fn emit_items(&self, views: &[ItemView]) {
        for v in views {
            self.host.emit_item(v.clone());
        }
    }

    /// Runs `f` on an item of the given session and emits its new state.
    fn update<R>(&self, sid: u64, id: u32, f: impl FnOnce(&mut Item) -> R) -> Option<R> {
        let mut g = self.lock();
        let s = g.as_mut().filter(|s| s.id == sid)?;
        let item = s.item(id)?;
        let r = f(item);
        let view = item.view();
        drop(g);
        self.emit_items(&[view]);
        Some(r)
    }

    fn volume_matches(&self, root: &Path, serial: u32, from_folder: bool) -> Result<(), &'static str> {
        if from_folder {
            return if root.is_dir() { Ok(()) } else { Err("cardMissing") };
        }
        match self.host.volume_serial(root) {
            Some(actual) if actual == serial => Ok(()),
            Some(_) => Err("cardChanged"),
            None => Err("cardMissing"),
        }
    }

    fn card_gone(&self, sid: u64) -> bool {
        let info = self
            .lock()
            .as_ref()
            .filter(|s| s.id == sid)
            .map(|s| (s.root.clone(), s.serial, s.from_folder));
        info.is_none_or(|(root, serial, from_folder)| {
            self.volume_matches(&root, serial, from_folder).is_err()
        })
    }

    fn spawn_workers(self: &Arc<Self>, sid: u64, cancel_rx: watch::Receiver<bool>) {
        for _ in 0..CHECK_WORKERS {
            spawn_task(self.clone().check_worker(sid, cancel_rx.clone()));
        }
        for _ in 0..READY_WORKERS {
            spawn_task(self.clone().ready_worker(sid, cancel_rx.clone()));
        }
    }

    // ------------------------------------------------------------ lifecycle

    pub fn drives_changed(self: &Arc<Self>, current: &[Drive], added: &[Drive]) {
        let mut start = None;
        {
            let mut g = self.lock();
            let mut changed = false;
            if let Some(s) = g.as_mut().filter(|s| !s.from_folder) {
                let here = current.iter().find(|d| d.serial == s.serial);
                match (s.present, here) {
                    (true, None) => {
                        log::info!("card removed");
                        s.present = false;
                        changed = true;
                    }
                    (false, Some(d)) if !s.erased => {
                        log::info!("card returned at {}", d.root.display());
                        s.root = d.root.clone();
                        s.present = true;
                        changed = true;
                        self.notify.notify_waiters();
                    }
                    _ => {}
                }
            }
            // An erased card that was taken out is finished.
            if g.as_ref().is_some_and(|s| s.erased && !s.present)
                && let Some(old) = g.take()
            {
                self.active_session_id.store(0, Ordering::SeqCst);
                self.retire(old);
                changed = true;
            }
            if changed {
                self.emit_session(&g);
            }
            // A real card always replaces a test folder.
            let busy = g.as_ref().is_some_and(|s| s.present && !s.from_folder);
            if !busy {
                let current_serial = g.as_ref().filter(|s| !s.from_folder).map(|s| s.serial);
                start = added.iter().find(|d| Some(d.serial) != current_serial).cloned();
            }
        }
        if let Some(d) = start {
            log::info!("card inserted at {}", d.root.display());
            self.start(d.root, d.serial, false);
        }
    }

    /// Manual open (tray click / relaunch): if no session is active, rediscover
    /// any trail camera card that is already inserted.
    pub fn rediscover_if_idle(self: &Arc<Self>) -> bool {
        if self.lock().is_some() {
            return false;
        }
        let Some(drive) = self.host.list_drives().into_iter().next() else {
            return false;
        };
        log::info!("rediscovered inserted card at {}", drive.root.display());
        self.start_internal(drive.root, drive.serial, false, true, false)
    }

    /// Dev launch with TRAILMIX_TEST_CARD: open the folder unless the card
    /// watcher already found a real card.
    pub fn start_test_folder(self: &Arc<Self>, root: PathBuf) {
        if self.lock().as_ref().is_some_and(|s| s.present && !s.from_folder) {
            log::info!("a card is in; not opening test folder {}", root.display());
            return;
        }
        self.start(root, 0, true);
    }

    pub fn start(self: &Arc<Self>, root: PathBuf, serial: u32, from_folder: bool) {
        let _ = self.start_internal(root, serial, from_folder, false, true);
    }

    fn start_internal(
        self: &Arc<Self>,
        root: PathBuf,
        serial: u32,
        from_folder: bool,
        only_if_idle: bool,
        bring_to_front: bool,
    ) -> bool {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let cache = self.cache_root.join(id.to_string());
        let _ = fs::create_dir_all(cache.join("thumbs"));
        let items: Vec<Item> = scan(&root)
            .into_iter()
            .enumerate()
            .map(|(i, f)| {
                let key = Library::key(serial, &f.rel, f.size, f.modified);
                Item {
                    id: i as u32,
                    kind: f.kind,
                    ext: f.ext,
                    rel: f.rel,
                    modified: f.modified,
                    size: f.size,
                    saved_to: self.library.saved_copy(&key),
                    key,
                    stage: Stage::Found,
                    progress: 0.0,
                    thumb: None,
                    file: None,
                    duration: None,
                    problem: None,
                    recipe: None,
                    save_wanted: false,
                    saving: false,
                    order: i as i64,
                }
            })
            .collect();
        log::info!("session {id}: {} files on {}", items.len(), root.display());
        let (cancel, cancel_rx) = watch::channel(false);
        {
            let mut g = self.lock();
            if only_if_idle && g.is_some() {
                drop(g);
                let _ = fs::remove_dir_all(&cache);
                return false;
            }
            self.active_session_id.store(id, Ordering::SeqCst);
            if let Some(old) = g.replace(Session {
                id,
                root,
                serial,
                from_folder,
                present: true,
                erasing: false,
                erased: false,
                items,
                cache,
                cancel,
                next_order: -1,
            }) {
                self.retire(old);
            }
            self.emit_session(&g);
        }
        self.spawn_workers(id, cancel_rx);
        if bring_to_front {
            self.host.bring_to_front();
        }
        true
    }

    /// Stops a session's work and deletes its cache folder.
    fn retire(&self, s: Session) {
        let _ = s.cancel.send(true);
        let cache = s.cache;
        spawn_task(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let _ = tokio::fs::remove_dir_all(cache).await;
        });
    }

    /// Called when the main window closes so background workers stop and
    /// temporary cache files are removed while TrailMix stays in the tray.
    pub fn close_session(&self) {
        let old = {
            let mut g = self.lock();
            let old = g.take();
            self.active_session_id.store(0, Ordering::SeqCst);
            old
        };
        if let Some(old) = old {
            log::info!("window closed; retiring session {}", old.id);
            self.retire(old);
        }
    }

    /// App is quitting: stop everything and delete the whole cache.
    pub fn shutdown(&self) {
        let old = {
            let mut g = self.lock();
            let old = g.take();
            self.active_session_id.store(0, Ordering::SeqCst);
            old
        };
        if let Some(s) = old {
            let _ = s.cancel.send(true);
        }
        // Workers kill ffmpeg on other threads; until they do, Windows
        // won't delete the files it has open. Keep trying for a moment.
        let mut last_err = None;
        for attempt in 1..=30 {
            match fs::remove_dir_all(&self.cache_root) {
                Ok(()) => return log::info!("cache cleared (attempt {attempt})"),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(e) => last_err = Some(e),
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(e) = last_err {
            log::warn!("could not clear cache {}: {e}", self.cache_root.display());
        }
    }

    // ------------------------------------------------------------ commands

    pub fn prioritize(&self, sid: u64, id: u32) {
        let mut g = self.lock();
        if let Some(s) = g.as_mut().filter(|s| s.id == sid) {
            let order = s.next_order;
            if let Some(item) = s.item(id) {
                item.order = order;
                s.next_order -= 1;
            }
        }
        drop(g);
        self.notify.notify_waiters();
    }

    /// Marks items to be saved; ready ones are saved now, the rest as soon
    /// as they're ready. `None` means everything.
    pub fn request_save(self: &Arc<Self>, sid: u64, ids: Option<Vec<u32>>) -> Vec<ItemView> {
        let mut views = vec![];
        let mut now = vec![];
        {
            let mut g = self.lock();
            let Some(s) = g.as_mut().filter(|s| s.id == sid && !s.erased && !s.erasing) else {
                return vec![];
            };
            for item in s.items.iter_mut() {
                let wanted = ids.as_ref().is_none_or(|ids| ids.contains(&item.id));
                if !wanted || item.saved_to.is_some() || item.stage == Stage::Failed {
                    continue;
                }
                item.save_wanted = true;
                if item.stage == Stage::Ready && !item.saving {
                    item.saving = true;
                    now.push(item.id);
                }
                views.push(item.view());
            }
        }
        self.emit_items(&views);
        for id in now {
            spawn_task(self.clone().save_item(sid, id));
        }
        views
    }

    async fn save_item(self: Arc<Self>, sid: u64, id: u32) {
        let _guard = self.save_lock.lock().await;
        let job = self
            .update(sid, id, |i| {
                if !i.saving || i.saved_to.is_some() {
                    return None;
                }
                match i.file.clone() {
                    Some(f) => Some((
                        f,
                        i.modified,
                        i.output_name().rsplit('.').next().unwrap_or("mp4").to_string(),
                    )),
                    None => {
                        i.saving = false;
                        i.save_wanted = false;
                        None
                    }
                }
            })
            .flatten();
        let Some((file, modified, ext)) = job else {
            return;
        };
        let core = self.clone();
        let res = tokio::task::spawn_blocking(move || {
            let dest = core.library.destination(modified, &ext);
            library::place(&file, &dest, modified).map(|_| dest)
        })
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)));
        self.finish_save(sid, id, res, true);
    }

    fn finish_save(&self, sid: u64, id: u32, res: std::io::Result<PathBuf>, emit_notice: bool) {
        let key = self.update(sid, id, |i| {
            i.saving = false;
            i.save_wanted = false;
            match &res {
                Ok(dest) => {
                    i.saved_to = Some(dest.clone());
                    Some(i.key.clone())
                }
                Err(_) => None,
            }
        });
        match (res, key.flatten()) {
            (Ok(dest), Some(key)) => {
                log::info!("saved {}", dest.display());
                self.library.remember(key, dest);
            }
            (Err(e), _) => {
                log::error!("save failed: {e}");
                if emit_notice {
                    self.host.emit_notice(Notice::SaveFailed);
                }
            }
            _ => {}
        }
    }

    /// Copies a file TrailMix couldn't open straight off the card.
    pub async fn save_original(self: &Arc<Self>, sid: u64, id: u32) -> Result<(), String> {
        let (root, serial, from_folder, src, modified, ext) = {
            let mut g = self.lock();
            let s = g.as_mut().filter(|s| s.id == sid).ok_or("staleSession")?;
            if s.erased || s.erasing {
                return Err("staleSession".into());
            }
            if !s.present {
                return Err("cardMissing".into());
            }
            let (root, serial, from_folder) = (s.root.clone(), s.serial, s.from_folder);
            let item = s.item(id).ok_or("no such item")?;
            if item.saved_to.is_some() || item.saving {
                return Ok(());
            }
            (root.clone(), serial, from_folder, root.join(&item.rel), item.modified, item.ext.clone())
        };

        if let Err(e) = self.volume_matches(&root, serial, from_folder) {
            return Err(e.into());
        }

        // Mark as actively saving so close/erase warnings protect this original save too.
        let started = {
            let mut g = self.lock();
            let Some(s) = g.as_mut().filter(|s| s.id == sid) else {
                return Err("staleSession".into());
            };
            if s.erased || s.erasing {
                return Err("staleSession".into());
            }
            if !s.present {
                return Err("cardMissing".into());
            }
            let Some(item) = s.item(id) else {
                return Err("no such item".into());
            };
            if item.saved_to.is_some() || item.saving {
                return Ok(());
            }
            item.saving = true;
            item.save_wanted = true;
            item.view()
        };
        self.emit_items(&[started]);

        let _guard = self.save_lock.lock().await;

        // Revalidate session and volume after waiting for save_lock.
        let still_valid = {
            let g = self.lock();
            g.as_ref().is_some_and(|s| s.id == sid && s.present && !s.erased && !s.erasing)
        };
        if !still_valid {
            self.update(sid, id, |i| {
                i.saving = false;
                i.save_wanted = false;
            });
            return Err("staleSession".into());
        }
        if let Err(e) = self.volume_matches(&root, serial, from_folder) {
            self.update(sid, id, |i| {
                i.saving = false;
                i.save_wanted = false;
            });
            return Err(e.into());
        }

        let core = self.clone();
        let res = tokio::task::spawn_blocking(move || {
            let dest = core.library.destination(modified, &ext);
            library::place(&src, &dest, modified).map(|_| dest)
        })
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)));
        let ok = res.is_ok();
        self.finish_save(sid, id, res, false);
        if ok {
            Ok(())
        } else {
            match self.volume_matches(&root, serial, from_folder) {
                Err(e) => Err(e.into()),
                Ok(()) => Err("failed".into()),
            }
        }
    }

    /// Deletes the media files TrailMix found (never formats the card).
    /// Bound strictly to `sid` and the actual volume serial.
    /// "eraseInterrupted" means a card/session change stopped deletion after it began.
    pub async fn erase(self: &Arc<Self>, sid: u64, force_cancel_saves: bool) -> Result<(), String> {
        let (root, serial, from_folder, cache) = {
            let g = self.lock();
            let s = g.as_ref().filter(|s| s.id == sid).ok_or("staleSession")?;
            if s.erased {
                return Ok(());
            }
            if s.erasing {
                return Err("busy".into());
            }
            if !s.present {
                return Err("cardMissing".into());
            }
            if !force_cancel_saves && s.pending_save_count() > 0 {
                return Err("savesPending".into());
            }
            (s.root.clone(), s.serial, s.from_folder, s.cache.clone())
        };

        // Revalidate actual volume BEFORE touching the card (even the write-test file).
        if let Err(e) = self.volume_matches(&root, serial, from_folder) {
            self.mark_card_absent_if_same(sid);
            return Err(e.into());
        }

        // Find out about the lock switch before stopping any work.
        let probe_dir = if root.join("DCIM").is_dir() { root.join("DCIM") } else { root.clone() };
        let probe = probe_dir.join(".trailmix-write-test");
        match fs::OpenOptions::new().write(true).create(true).truncate(true).open(&probe) {
            Ok(f) => {
                drop(f);
                let _ = fs::remove_file(&probe);
            }
            Err(e) if e.raw_os_error() == Some(19) => return Err("locked".into()),
            Err(e) => {
                if let Err(vol_err) = self.volume_matches(&root, serial, from_folder) {
                    self.mark_card_absent_if_same(sid);
                    return Err(vol_err.into());
                }
                log::error!("erase: card not writable: {e}");
                return Err("failed".into());
            }
        }

        // Revalidate volume & session before cancelling workers and entering erase state.
        if let Err(e) = self.volume_matches(&root, serial, from_folder) {
            self.mark_card_absent_if_same(sid);
            return Err(e.into());
        }

        let (targets, cleared_views) = {
            let mut g = self.lock();
            let s = g.as_mut().filter(|s| s.id == sid).ok_or("staleSession")?;
            if s.erased {
                return Ok(());
            }
            if s.erasing {
                return Err("busy".into());
            }
            if !s.present {
                return Err("cardMissing".into());
            }
            if !force_cancel_saves && s.pending_save_count() > 0 {
                return Err("savesPending".into());
            }
            let mut cleared = vec![];
            for item in s.items.iter_mut() {
                if item.save_wanted && !item.saving {
                    item.save_wanted = false;
                    cleared.push(item.view());
                }
            }
            let targets: Vec<(u32, PathBuf)> =
                s.items.iter().map(|i| (i.id, s.root.join(&i.rel))).collect();
            s.erasing = true;
            let _ = s.cancel.send(true);
            (targets, cleared)
        };
        self.emit_items(&cleared_views);

        // Let any active file copy finish cleanly before deleting files or cache.
        {
            let _guard = self.save_lock.lock().await;
        }

        // Give ffmpeg/ffprobe a moment to let go of open card handles.
        if !self.erase_delay.is_zero() {
            tokio::time::sleep(self.erase_delay).await;
        }

        // Revalidate session AND actual volume AFTER the delay, before deleting anything.
        let present = {
            let g = self.lock();
            g.as_ref().filter(|s| s.id == sid && s.erasing).ok_or("staleSession")?.present
        };
        if !present {
            // The watcher already recorded removal. Restore workers without
            // overwriting a reinsertion that may have occurred since the check.
            self.recover_after_erase(sid, &[], None);
            return Err("cardMissing".into());
        }
        if let Err(e) = self.volume_matches(&root, serial, from_folder) {
            self.recover_after_erase(sid, &[], Some(e));
            return Err(e.into());
        }

        let core = self.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            let mut removed_ids = Vec::new();
            let mut failed_ids = Vec::new();
            let mut locked = false;
            let mut aborted: Option<&'static str> = None;

            for (item_id, path) in targets {
                if core.active_session_id.load(Ordering::SeqCst) != sid {
                    aborted = Some("staleSession");
                    break;
                }
                if let Err(e) = core.volume_matches(&root, serial, from_folder) {
                    aborted = Some(e);
                    break;
                }
                match fs::remove_file(&path) {
                    Ok(()) => removed_ids.push(item_id),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => removed_ids.push(item_id),
                    Err(e) if e.raw_os_error() == Some(19) => {
                        log::error!("erase {}: write-protected ({e})", path.display());
                        failed_ids.push(item_id);
                        locked = true;
                        break;
                    }
                    Err(e) => {
                        log::error!("erase {}: {e}", path.display());
                        failed_ids.push(item_id);
                    }
                }
            }
            (removed_ids, failed_ids, locked, aborted)
        })
        .await
        .unwrap_or_else(|_| (vec![], vec![], false, Some("failed")));

        let (removed_ids, failed_ids, locked, aborted) = outcome;
        let complete = failed_ids.is_empty() && aborted.is_none() && !locked;

        if complete {
            let finished = {
                let mut g = self.lock();
                if let Some(s) = g.as_mut().filter(|s| s.id == sid) {
                    let removed_set: HashSet<u32> = removed_ids.iter().copied().collect();
                    s.items.retain(|i| !removed_set.contains(&i.id));
                    s.erasing = false;
                    if s.items.is_empty() {
                        s.erased = true;
                        self.emit_session(&g);
                        true
                    } else {
                        false
                    }
                } else {
                    return Err("staleSession".into());
                }
            };
            if finished {
                let _ = tokio::fs::remove_dir_all(cache).await;
                return Ok(());
            }
        }

        // Partial erase, error, or abort: keep remaining items visible and recover workers.
        self.recover_after_erase(sid, &removed_ids, aborted);
        let interrupted = aborted.is_some() && !removed_ids.is_empty();
        for id in removed_ids {
            let _ = tokio::fs::remove_dir_all(cache.join(id.to_string())).await;
            let _ = tokio::fs::remove_file(cache.join("thumbs").join(format!("{id}.jpg"))).await;
        }

        if interrupted {
            Err("eraseInterrupted".into())
        } else if locked {
            Err("locked".into())
        } else if let Some(a) = aborted {
            Err(a.into())
        } else {
            Err("failed".into())
        }
    }

    fn mark_card_absent_if_same(&self, sid: u64) {
        let mut g = self.lock();
        if let Some(s) = g.as_mut().filter(|s| s.id == sid && !s.from_folder && s.present) {
            s.present = false;
            self.emit_session(&g);
        }
    }

    /// Restores session `sid` after a partial or aborted erase without ever
    /// touching a replacement session.
    fn recover_after_erase(
        self: &Arc<Self>,
        sid: u64,
        removed_ids: &[u32],
        aborted: Option<&'static str>,
    ) {
        let removed_set: HashSet<u32> = removed_ids.iter().copied().collect();
        let respawn = {
            let mut g = self.lock();
            let Some(s) = g.as_mut().filter(|s| s.id == sid) else {
                return;
            };
            s.erasing = false;
            s.erased = false;
            if !removed_set.is_empty() {
                s.items.retain(|i| !removed_set.contains(&i.id));
            }
            if matches!(aborted, Some("cardChanged" | "cardMissing")) && !s.from_folder {
                s.present = false;
            }
            for item in s.items.iter_mut() {
                if item.stage == Stage::Checking {
                    item.stage = Stage::Found;
                } else if item.stage == Stage::Working {
                    item.stage = Stage::Waiting;
                    item.progress = 0.0;
                }
            }
            let (cancel, cancel_rx) = watch::channel(false);
            s.cancel = cancel;
            self.emit_session(&g);
            Some(cancel_rx)
        };
        if let Some(cancel_rx) = respawn {
            self.spawn_workers(sid, cancel_rx);
            self.notify.notify_waiters();
        }
    }

    // ------------------------------------------------------------ workers

    fn pick<T>(&self, sid: u64, f: impl FnOnce(&mut Session) -> Option<T>) -> Pick<T> {
        let mut g = self.lock();
        match g.as_mut() {
            Some(s) if s.id == sid && !s.erased && !s.erasing => {
                if !s.present {
                    return Pick::Idle;
                }
                match f(s) {
                    Some(job) => Pick::Job(job),
                    None => Pick::Idle,
                }
            }
            Some(s) if s.id == sid && s.erasing => Pick::Stop,
            _ => Pick::Stop,
        }
    }

    async fn idle(&self, cancel: &mut watch::Receiver<bool>) {
        tokio::select! {
            _ = self.notify.notified() => {}
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            _ = media::cancelled(cancel) => {}
        }
    }

    async fn check_worker(self: Arc<Self>, sid: u64, mut cancel: watch::Receiver<bool>) {
        loop {
            if *cancel.borrow() {
                return;
            }
            let job = self.pick(sid, |s| {
                let item = s
                    .items
                    .iter_mut()
                    .filter(|i| i.stage == Stage::Found)
                    .min_by_key(|i| i.order)?;
                item.stage = Stage::Checking;
                Some((item.id, item.kind, s.root.join(&item.rel), item.size, s.cache.join("thumbs")))
            });
            let (id, kind, src, size, thumbs) = match job {
                Pick::Job(j) => j,
                Pick::Idle => {
                    self.idle(&mut cancel).await;
                    continue;
                }
                Pick::Stop => return,
            };
            if *cancel.borrow() {
                return;
            }

            let thumb = thumbs.join(format!("{id}.jpg"));
            let outcome = self.check(&src, size, kind, &thumb, &mut cancel).await;
            if *cancel.borrow() {
                return;
            }
            match outcome {
                Err(CheckError::Cancelled) => return,
                Err(CheckError::Problem(_)) if self.card_gone(sid) => {
                    self.update(sid, id, |i| i.stage = Stage::Found);
                    continue;
                }
                Ok((recipe, duration, has_thumb)) => {
                    self.update(sid, id, |i| {
                        i.duration = duration;
                        i.recipe = Some(recipe);
                        i.thumb = has_thumb.then(|| thumb.clone());
                        if let Some(saved) = i.saved_to.clone() {
                            i.stage = Stage::Ready;
                            i.file = Some(saved);
                        } else {
                            i.stage = Stage::Waiting;
                        }
                    });
                }
                Err(CheckError::Problem(problem)) => {
                    self.update(sid, id, |i| {
                        i.stage = Stage::Failed;
                        i.problem = Some(problem);
                        i.save_wanted = false;
                        i.saving = false;
                        i.thumb = thumb.is_file().then(|| thumb.clone());
                    });
                }
            }
            self.notify.notify_waiters();
        }
    }

    /// Probe + thumbnail. Returns (recipe, duration, has thumbnail).
    async fn check(
        &self,
        src: &Path,
        size: u64,
        kind: Kind,
        thumb: &Path,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<(Recipe, Option<f64>, bool), CheckError> {
        if size == 0 {
            return Err(CheckError::Problem(Problem::Empty));
        }
        if kind == Kind::Photo {
            return match media::thumbnail_cancellable(&self.tools, src, thumb, None, Some(cancel))
                .await
            {
                Ok(()) => Ok((Recipe::Copy, None, true)),
                Err(RunError::Cancelled) => Err(CheckError::Cancelled),
                Err(RunError::Failed(e)) => {
                    log::warn!("photo thumbnail failed for {}: {e}", src.display());
                    Err(CheckError::Problem(Problem::Damaged))
                }
            };
        }
        let probe = media::probe_cancellable(&self.tools, src, Some(cancel)).await.map_err(|e| {
            match e {
                RunError::Cancelled => CheckError::Cancelled,
                RunError::Failed(msg) => {
                    log::warn!("probe failed for {}: {msg}", src.display());
                    CheckError::Problem(Problem::Damaged)
                }
            }
        })?;
        let ext = src.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let recipe = media::recipe(&probe, &ext).ok_or_else(|| {
            log::warn!("no video stream in {}", src.display());
            CheckError::Problem(Problem::Damaged)
        })?;
        log::info!(
            "{}: {} / {:?} / audio {:?} / {:.1}s -> {:?}",
            src.display(),
            probe.format,
            probe.video.as_ref().map(|v| (&v.codec, &v.pix_fmt, &v.profile, v.width, v.height, v.fps)),
            probe.audio.as_ref().map(|a| (&a.codec, a.channels)),
            probe.duration.unwrap_or(0.0),
            recipe
        );
        let has_thumb =
            match media::thumbnail_cancellable(&self.tools, src, thumb, probe.duration, Some(cancel))
                .await
            {
                Ok(()) => true,
                Err(RunError::Cancelled) => return Err(CheckError::Cancelled),
                Err(RunError::Failed(e)) => {
                    log::warn!("thumbnail failed for {}: {e}", src.display());
                    false
                }
            };
        Ok((recipe, probe.duration, has_thumb))
    }

    async fn ready_worker(self: Arc<Self>, sid: u64, mut cancel: watch::Receiver<bool>) {
        loop {
            if *cancel.borrow() {
                return;
            }
            let job = self.pick(sid, |s| {
                let item = s
                    .items
                    .iter_mut()
                    .filter(|i| i.stage == Stage::Waiting)
                    .min_by_key(|i| i.order)?;
                item.stage = Stage::Working;
                item.progress = 0.0;
                let out_dir = s.cache.join(item.id.to_string());
                Some((
                    item.id,
                    s.root.join(&item.rel),
                    out_dir.join(item.output_name()),
                    item.recipe.unwrap_or(Recipe::Copy),
                    item.duration,
                ))
            });
            let (id, src, out, recipe, duration) = match job {
                Pick::Job(j) => j,
                Pick::Idle => {
                    self.idle(&mut cancel).await;
                    continue;
                }
                Pick::Stop => return,
            };
            let _ = self.update(sid, id, |_| ());

            let core = self.clone();
            let mut last = Instant::now();
            let mut on_progress = move |p: f32| {
                if last.elapsed() >= Duration::from_millis(150) {
                    last = Instant::now();
                    core.update(sid, id, |i| i.progress = p);
                }
            };
            let _ = tokio::fs::create_dir_all(out.parent().unwrap()).await;
            let started = Instant::now();
            let res = match recipe {
                Recipe::Copy => media::copy_file(&src, &out, &mut cancel, on_progress).await,
                Recipe::Remux { copy_audio } => {
                    media::remux(&self.tools, &src, &out, copy_audio, duration, &mut cancel, on_progress)
                        .await
                }
                Recipe::Encode(spec) => {
                    let encoder = self.encoder().await;
                    let first = media::encode(
                        &self.tools, &src, &out, spec, encoder, duration, &mut cancel, &mut on_progress,
                    )
                    .await;
                    match first {
                        // The hardware encoder can choke on odd files; give
                        // the CPU encoder one try before giving up.
                        Err(RunError::Failed(msg)) if encoder == Encoder::Hardware && !self.card_gone(sid) => {
                            log::warn!("hardware encode failed for {}, retrying with libx264:\n{msg}", src.display());
                            media::encode(
                                &self.tools, &src, &out, spec, Encoder::Software, duration, &mut cancel,
                                &mut on_progress,
                            )
                            .await
                        }
                        other => other,
                    }
                }
            };
            if *cancel.borrow() {
                return;
            }
            match res {
                Ok(()) => {
                    log::info!("ready in {:.1?}: {}", started.elapsed(), out.display());
                    let save_now = self
                        .update(sid, id, |i| {
                            i.stage = Stage::Ready;
                            i.progress = 1.0;
                            i.file = Some(out.clone());
                            let save = i.save_wanted && !i.saving && i.saved_to.is_none();
                            if save {
                                i.saving = true;
                            }
                            save
                        })
                        .unwrap_or(false);
                    if save_now {
                        spawn_task(self.clone().save_item(sid, id));
                    }
                }
                Err(RunError::Cancelled) => return,
                Err(RunError::Failed(msg)) => {
                    if self.card_gone(sid) {
                        self.update(sid, id, |i| {
                            i.stage = Stage::Waiting;
                            i.progress = 0.0;
                        });
                    } else {
                        log::error!("could not make {} playable:\n{msg}", src.display());
                        self.update(sid, id, |i| {
                            i.stage = Stage::Failed;
                            i.problem = Some(Problem::Failed);
                            i.save_wanted = false;
                            i.saving = false;
                        });
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- scan

struct Found {
    rel: PathBuf,
    kind: Kind,
    ext: String,
    size: u64,
    modified: SystemTime,
}

/// Walks DCIM (or the folder itself, for test folders) for videos and
/// photos, newest first.
fn scan(root: &Path) -> Vec<Found> {
    let base = if root.join("DCIM").is_dir() { root.join("DCIM") } else { root.to_path_buf() };
    let mut out = vec![];
    let mut stack = vec![base];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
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
                rel: path.strip_prefix(root).unwrap_or(&path).to_path_buf(),
                kind,
                ext,
                size: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.rel.cmp(&a.rel)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::AtomicUsize;

    struct TestHost {
        swap_after_deletion: Mutex<Option<(Vec<PathBuf>, u32)>>,
        drives: Mutex<Vec<Drive>>,
        serials: Mutex<HashMap<PathBuf, Option<u32>>>,
        bring_to_front_calls: AtomicUsize,
        sessions: Mutex<Vec<Option<SessionView>>>,
    }

    impl TestHost {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                swap_after_deletion: Mutex::new(None),
                drives: Mutex::new(vec![]),
                serials: Mutex::new(HashMap::new()),
                bring_to_front_calls: AtomicUsize::new(0),
                sessions: Mutex::new(vec![]),
            })
        }

        fn set_serial(&self, root: &Path, serial: Option<u32>) {
            self.serials.lock().unwrap().insert(root.to_path_buf(), serial);
        }

        fn set_drives(&self, drives: Vec<Drive>) {
            *self.drives.lock().unwrap() = drives;
        }
    }

    impl Host for TestHost {
        fn emit_session(&self, view: Option<SessionView>) {
            self.sessions.lock().unwrap().push(view);
        }

        fn emit_item(&self, _view: ItemView) {}

        fn emit_notice(&self, _notice: Notice) {}

        fn bring_to_front(&self) {
            self.bring_to_front_calls.fetch_add(1, Ordering::SeqCst);
        }

        fn list_drives(&self) -> Vec<Drive> {
            self.drives.lock().unwrap().clone()
        }

        fn volume_serial(&self, root: &Path) -> Option<u32> {
            if let Some((paths, replacement)) = &*self.swap_after_deletion.lock().unwrap()
                && paths.iter().any(|path| !path.exists())
            {
                return Some(*replacement);
            }
            self.serials.lock().unwrap().get(root).copied().flatten()
        }
    }

    struct TempEnv {
        root: PathBuf,
    }

    impl TempEnv {
        fn new(name: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(1);
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "trailmix-session-test-{}-{}-{n}",
                std::process::id(),
                name
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn card(&self, label: &str, files: &[(&str, &[u8])]) -> PathBuf {
            let dir = self.root.join(label);
            let dcim = dir.join("DCIM").join("100MEDIA");
            fs::create_dir_all(&dcim).unwrap();
            for (name, bytes) in files {
                fs::write(dcim.join(name), bytes).unwrap();
            }
            dir
        }

        fn core(&self, host: Arc<TestHost>, erase_delay: Duration) -> Arc<Core> {
            let lib = Library::open(self.root.join("library"), self.root.join("saved.json"));
            // Point tools at nonexistent binaries so tests never invoke real ffmpeg.
            let tools = Tools {
                ffmpeg: self.root.join("no-ffmpeg.exe"),
                ffprobe: self.root.join("no-ffprobe.exe"),
            };
            Core::with_host(host, tools, lib, self.root.join("cache"), erase_delay)
        }
    }

    impl Drop for TempEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    async fn wait_until(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if cond() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
        cond()
    }

    #[tokio::test]
    async fn erase_rejects_stale_session_and_preserves_replacement() {
        let env = TempEnv::new("stale-session");
        let card_a = env.card("card_a", &[("A.JPG", b"photo-a")]);
        let card_b = env.card("card_b", &[("B.JPG", b"photo-b")]);
        let host = TestHost::new();
        host.set_serial(&card_a, Some(0x1111));
        host.set_serial(&card_b, Some(0x2222));
        let core = env.core(host, Duration::from_millis(10));

        core.start(card_a.clone(), 0x1111, false);
        let sid1 = core.snapshot().unwrap().id;

        core.start(card_b.clone(), 0x2222, false);
        let sid2 = core.snapshot().unwrap().id;
        assert_ne!(sid1, sid2);

        let err = core.erase(sid1, false).await.unwrap_err();
        assert_eq!(err, "staleSession");
        assert!(card_a.join("DCIM/100MEDIA/A.JPG").exists());
        assert!(card_b.join("DCIM/100MEDIA/B.JPG").exists());

        let snap = core.snapshot().unwrap();
        assert_eq!(snap.id, sid2);
        assert!(!snap.erased);
        assert_eq!(snap.items.len(), 1);
    }

    #[tokio::test]
    async fn erase_rejects_volume_swap_at_same_path_before_touching_card() {
        let env = TempEnv::new("same-path-swap");
        let card = env.card("slot_e", &[("CLIP1.AVI", b"new-card-video")]);
        let host = TestHost::new();
        host.set_serial(&card, Some(0xAAAA));
        let core = env.core(host.clone(), Duration::from_millis(10));

        core.start(card.clone(), 0xAAAA, false);
        let sid = core.snapshot().unwrap().id;

        // Card B is inserted into the exact same drive root before watcher polls.
        host.set_serial(&card, Some(0xBBBB));

        let err = core.erase(sid, false).await.unwrap_err();
        assert_eq!(err, "cardChanged");
        assert!(card.join("DCIM/100MEDIA/CLIP1.AVI").exists());
        assert!(!card.join("DCIM/.trailmix-write-test").exists());

        let snap = core.snapshot().unwrap();
        assert!(!snap.erased);
        assert!(!snap.present);
        assert_eq!(snap.items.len(), 1);
    }

    #[tokio::test]
    async fn watcher_removal_during_erase_allows_retry_after_reinsertion() {
        let env = TempEnv::new("erase-reinsert");
        let card = env.card("slot", &[("A.AVI", b"original")]);
        let host = TestHost::new();
        host.set_serial(&card, Some(1));
        let core = env.core(host.clone(), Duration::ZERO);
        let drive = Drive { root: card.clone(), serial: 1 };
        core.start(card.clone(), 1, false);
        let sid = core.snapshot().unwrap().id;

        // Hold erase at the save barrier until the watcher reports removal.
        let guard = core.save_lock.lock().await;
        let task = {
            let core = core.clone();
            tokio::spawn(async move { core.erase(sid, false).await })
        };
        assert!(wait_until(Duration::from_secs(1), || core.lock().as_ref().unwrap().erasing).await);
        host.set_serial(&card, None);
        core.drives_changed(&[], &[]);
        drop(guard);
        assert_eq!(task.await.unwrap().unwrap_err(), "cardMissing");
        assert!(card.join("DCIM/100MEDIA/A.AVI").exists());
        host.set_serial(&card, Some(1));
        core.drives_changed(std::slice::from_ref(&drive), std::slice::from_ref(&drive));
        assert!(core.snapshot().unwrap().present);
        core.erase(sid, false).await.unwrap();
        assert!(core.snapshot().unwrap().erased);
    }

    #[tokio::test]
    async fn swap_after_first_deletion_reports_interruption_and_keeps_remaining_item() {
        let env = TempEnv::new("partial-swap");
        let card = env.card("slot", &[("A.AVI", b"a"), ("B.AVI", b"b")]);
        let host = TestHost::new();
        host.set_serial(&card, Some(1));
        let dir = card.join("DCIM/100MEDIA");
        *host.swap_after_deletion.lock().unwrap() = Some((vec![dir.join("A.AVI"), dir.join("B.AVI")], 2));
        let core = env.core(host, Duration::ZERO);
        core.start(card, 1, false);
        let sid = core.snapshot().unwrap().id;
        assert_eq!(core.erase(sid, false).await.unwrap_err(), "eraseInterrupted");
        let snapshot = core.snapshot().unwrap();
        assert!(!snapshot.present && !snapshot.erased);
        assert_eq!(snapshot.items.len(), 1);
        assert!(dir.join(&snapshot.items[0].name).exists());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn erase_revalidates_volume_after_delay_and_aborts_on_swap() {
        let env = TempEnv::new("delay-volume-swap");
        let card = env.card("slot_e", &[("CLIP1.AVI", b"important")]);
        let host = TestHost::new();
        host.set_serial(&card, Some(0x1111));
        let core = env.core(host.clone(), Duration::from_millis(160));

        core.start(card.clone(), 0x1111, false);
        let sid = core.snapshot().unwrap().id;

        let erase_task = {
            let core = core.clone();
            tokio::spawn(async move { core.erase(sid, false).await })
        };

        // Swap the card mid-delay (after write probe passed, before deletion starts).
        tokio::time::sleep(Duration::from_millis(45)).await;
        host.set_serial(&card, Some(0x9999));

        let err = erase_task.await.unwrap().unwrap_err();
        assert_eq!(err, "cardChanged");
        assert!(card.join("DCIM/100MEDIA/CLIP1.AVI").exists());
        let snap = core.snapshot().unwrap();
        assert!(!snap.erased);
        assert_eq!(snap.items.len(), 1);
    }

    #[tokio::test]
    async fn erase_aborts_after_delay_when_session_replaced_without_mutating_new_session() {
        let env = TempEnv::new("delay-session-swap");
        let card_a = env.card("card_a", &[("A.AVI", b"aaa")]);
        let card_b = env.card("card_b", &[("B.AVI", b"bbb")]);
        let host = TestHost::new();
        host.set_serial(&card_a, Some(0x1111));
        host.set_serial(&card_b, Some(0x2222));
        let core = env.core(host, Duration::from_millis(160));

        let drive_a = Drive { root: card_a.clone(), serial: 0x1111 };
        let drive_b = Drive { root: card_b.clone(), serial: 0x2222 };
        core.drives_changed(std::slice::from_ref(&drive_a), std::slice::from_ref(&drive_a));
        let sid1 = core.snapshot().unwrap().id;

        let erase_task = {
            let core = core.clone();
            tokio::spawn(async move { core.erase(sid1, false).await })
        };

        tokio::time::sleep(Duration::from_millis(45)).await;
        core.drives_changed(std::slice::from_ref(&drive_b), std::slice::from_ref(&drive_b));
        let sid2 = core.snapshot().unwrap().id;
        assert_ne!(sid1, sid2);

        let err = erase_task.await.unwrap().unwrap_err();
        assert_eq!(err, "staleSession");
        assert!(card_a.join("DCIM/100MEDIA/A.AVI").exists());
        assert!(card_b.join("DCIM/100MEDIA/B.AVI").exists());

        let snap = core.snapshot().unwrap();
        assert_eq!(snap.id, sid2);
        assert!(snap.present);
        assert!(!snap.erased);
        assert_eq!(snap.items.len(), 1);
    }

    #[tokio::test]
    async fn pending_saves_protect_erase_for_queued_and_original_saves() {
        let env = TempEnv::new("pending-saves");
        let card = env.card("card", &[("EMPTY.AVI", b"")]);
        let host = TestHost::new();
        host.set_serial(&card, Some(0x3333));
        let core = env.core(host, Duration::from_millis(10));

        core.start(card.clone(), 0x3333, false);
        let sid = core.snapshot().unwrap().id;

        // Wait for the 0-byte file to fail check.
        assert!(
            wait_until(Duration::from_secs(2), || {
                core.snapshot().unwrap().items[0].stage == Stage::Failed
            })
            .await
        );
        assert_eq!(core.pending_save_count(), 0);

        // Hold save_lock so save_original pauses while marked as saving.
        let guard = core.save_lock.lock().await;
        let save_task = {
            let core = core.clone();
            tokio::spawn(async move { core.save_original(sid, 0).await })
        };
        assert!(wait_until(Duration::from_secs(1), || core.pending_save_count() == 1).await);
        assert!(core.snapshot().unwrap().items[0].save_wanted);

        // Unforced erase must refuse while save_original is pending.
        let err = core.erase(sid, false).await.unwrap_err();
        assert_eq!(err, "savesPending");
        assert!(card.join("DCIM/100MEDIA/EMPTY.AVI").exists());

        // Release save_lock and let save_original complete cleanly.
        drop(guard);
        save_task.await.unwrap().unwrap();
        assert_eq!(core.pending_save_count(), 0);
        let item = &core.snapshot().unwrap().items[0];
        assert!(!item.save_wanted);
        assert!(item.saved_to.is_some());

        // Queued conversion save (Waiting + save_wanted) must also block unforced erase.
        {
            let mut g = core.lock();
            let s = g.as_mut().unwrap();
            s.items[0].stage = Stage::Waiting;
            s.items[0].saved_to = None;
            s.items[0].save_wanted = true;
            s.items[0].saving = false;
        }
        assert_eq!(core.pending_save_count(), 1);
        assert_eq!(core.erase(sid, false).await.unwrap_err(), "savesPending");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn partial_erase_keeps_remaining_files_recovers_and_allows_retry() {
        use std::os::windows::fs::OpenOptionsExt;

        let env = TempEnv::new("partial-erase");
        let card = env.card("card", &[("A.JPG", b"photo-a"), ("B.JPG", b"photo-b")]);
        let host = TestHost::new();
        host.set_serial(&card, Some(0x4444));
        let core = env.core(host, Duration::from_millis(10));

        core.start(card.clone(), 0x4444, false);
        let sid = core.snapshot().unwrap().id;

        let file_a = card.join("DCIM/100MEDIA/A.JPG");
        let file_b = card.join("DCIM/100MEDIA/B.JPG");
        // Hold exclusive handle on B.JPG so deletion fails on Windows.
        let lock_b = fs::OpenOptions::new().read(true).share_mode(0).open(&file_b).unwrap();

        let err = core.erase(sid, false).await.unwrap_err();
        assert_eq!(err, "failed");
        assert!(!file_a.exists());
        assert!(file_b.exists());

        let snap = core.snapshot().unwrap();
        assert!(!snap.erased);
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.items[0].name, "B.JPG");
        assert!(env.root.join("cache").join(sid.to_string()).exists());

        // Release lock and retry erasing the remaining file.
        drop(lock_b);
        core.erase(sid, false).await.unwrap();
        assert!(!file_b.exists());

        let snap = core.snapshot().unwrap();
        assert!(snap.erased);
        assert!(snap.items.is_empty());
    }

    #[tokio::test]
    async fn failed_probe_and_conversion_clear_save_wanted() {
        let env = TempEnv::new("failed-clears-save-wanted");
        let card = env.card(
            "card",
            &[("EMPTY.AVI", b""), ("DAMAGED.AVI", b"not-a-real-video")],
        );
        let host = TestHost::new();
        host.set_serial(&card, Some(0x5555));
        let core = env.core(host, Duration::from_millis(10));

        core.start(card.clone(), 0x5555, false);
        let sid = core.snapshot().unwrap().id;
        let _ = core.request_save(sid, None);

        // Both items fail check (Empty & Damaged); save_wanted must clear on both.
        assert!(
            wait_until(Duration::from_secs(2), || {
                let s = core.snapshot().unwrap();
                s.items.iter().all(|i| i.stage == Stage::Failed)
            })
            .await
        );
        let snap = core.snapshot().unwrap();
        assert!(snap.items.iter().all(|i| !i.save_wanted));
        assert_eq!(core.pending_save_count(), 0);

        // Simulate a conversion failure in ready_worker with save_wanted=true.
        {
            let mut g = core.lock();
            let s = g.as_mut().unwrap();
            let item = &mut s.items[0];
            item.stage = Stage::Waiting;
            item.problem = None;
            item.recipe = Some(Recipe::Remux { copy_audio: true });
            item.save_wanted = true;
            item.saving = false;
        }
        core.notify.notify_waiters();

        assert!(
            wait_until(Duration::from_secs(2), || {
                core.snapshot().unwrap().items[0].stage == Stage::Failed
            })
            .await
        );
        let item = &core.snapshot().unwrap().items[0];
        assert_eq!(item.problem, Some(Problem::Failed));
        assert!(!item.save_wanted);
        assert_eq!(core.pending_save_count(), 0);
    }

    #[tokio::test]
    async fn close_and_manual_reopen_rediscovers_without_auto_reopening() {
        let env = TempEnv::new("rediscover");
        let card = env.card("card", &[("CLIP.MP4", b"video")]);
        let drive = Drive { root: card.clone(), serial: 0x6666 };
        let host = TestHost::new();
        host.set_serial(&card, Some(0x6666));
        host.set_drives(vec![drive.clone()]);
        let core = env.core(host.clone(), Duration::from_millis(10));

        // Initial card insertion opens session and brings window to front.
        core.drives_changed(std::slice::from_ref(&drive), std::slice::from_ref(&drive));
        let sid1 = core.snapshot().unwrap().id;
        assert_eq!(host.bring_to_front_calls.load(Ordering::SeqCst), 1);

        // Deliberate window close retires session.
        core.close_session();
        assert!(core.snapshot().is_none());

        // Subsequent watcher poll with card still inserted (added=[]) must NOT auto-reopen.
        core.drives_changed(std::slice::from_ref(&drive), &[]);
        assert!(core.snapshot().is_none());
        assert_eq!(host.bring_to_front_calls.load(Ordering::SeqCst), 1);

        // Manual reopen rediscovers the still-inserted card.
        assert!(core.rediscover_if_idle());
        let snap = core.snapshot().unwrap();
        assert_ne!(snap.id, sid1);
        assert!(snap.present);
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.items[0].name, "CLIP.MP4");

        // Rediscovering while already active is a no-op and preserves the session.
        assert!(!core.rediscover_if_idle());
        assert_eq!(core.snapshot().unwrap().id, snap.id);
    }
}
