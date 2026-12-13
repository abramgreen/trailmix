//! One card = one session. Scans the card, then two kinds of workers run:
//!
//! - check workers (×4): ffprobe + thumbnail for each file, newest first
//! - ready workers (×2): copy/remux/encode each file into a playable MP4 in
//!   the cache. Two at once roughly halves the time: one ffmpeg can't keep
//!   both the CPU (MJPEG decode) and the GPU encoder busy.
//!
//! Every change is pushed to the window as an `item` or `session` event.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant, SystemTime},
};

use chrono::{DateTime, Local};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{watch, Notify};

use crate::{
    library::{self, Library},
    media::{self, Encoder, Recipe, RunError, Tools},
    watcher::Drive,
};

const CHECK_WORKERS: usize = 4;
const READY_WORKERS: usize = 2;
pub(crate) const VIDEO_EXTS: &[&str] = &["avi", "mp4", "mov", "m4v", "mkv", "mts", "3gp", "wmv"];
pub(crate) const PHOTO_EXTS: &[&str] = &["jpg", "jpeg"];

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

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    id: u32,
    kind: Kind,
    name: String,
    taken: i64,
    stage: Stage,
    progress: f32,
    thumb: Option<String>,
    file: Option<String>,
    duration: Option<f64>,
    problem: Option<Problem>,
    saved_to: Option<String>,
    save_wanted: bool,
}

impl Item {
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
            save_wanted: self.save_wanted && self.saved_to.is_none(),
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
    erased: bool,
    items: Vec<Item>,
    cache: PathBuf,
    cancel: watch::Sender<bool>,
    next_order: i64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    id: u64,
    present: bool,
    erased: bool,
    from_folder: bool,
    library_name: String,
    items: Vec<ItemView>,
}

impl Session {
    fn item(&mut self, id: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Notice {
    SaveFailed,
}

pub struct Core {
    app: AppHandle,
    tools: Tools,
    pub library: Library,
    cache_root: PathBuf,
    session: Mutex<Option<Session>>,
    notify: Notify,
    save_lock: tokio::sync::Mutex<()>,
    next_id: AtomicU64,
    encoder: tokio::sync::OnceCell<Encoder>,
}

enum Pick<T> {
    Job(T),
    Idle,
    Stop,
}

impl Core {
    pub fn new(app: AppHandle, tools: Tools, library: Library, cache_root: PathBuf) -> Arc<Self> {
        // Anything left here is from a previous run (or a crash).
        let _ = fs::remove_dir_all(&cache_root);
        let _ = fs::create_dir_all(&cache_root);
        Arc::new(Self {
            app,
            tools,
            library,
            cache_root,
            session: Mutex::new(None),
            notify: Notify::new(),
            save_lock: tokio::sync::Mutex::new(()),
            next_id: AtomicU64::new(1),
            encoder: tokio::sync::OnceCell::new(),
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

    fn emit_session(&self, guard: &Option<Session>) {
        let _ = self.app.emit("session", self.view_of(guard));
    }

    fn emit_items(&self, views: &[ItemView]) {
        for v in views {
            let _ = self.app.emit("item", v);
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

    fn root_of(&self, sid: u64) -> Option<PathBuf> {
        self.lock().as_ref().filter(|s| s.id == sid).map(|s| s.root.clone())
    }

    fn card_gone(&self, sid: u64) -> bool {
        self.root_of(sid).is_none_or(|r| !r.exists())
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
            if g.as_ref().is_some_and(|s| s.erased && !s.present) {
                if let Some(old) = g.take() {
                    self.retire(old);
                }
            }
            if changed || g.is_none() {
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
            if let Some(old) = g.replace(Session {
                id,
                root,
                serial,
                from_folder,
                present: true,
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
        for _ in 0..CHECK_WORKERS {
            tauri::async_runtime::spawn(self.clone().check_worker(id, cancel_rx.clone()));
        }
        for _ in 0..READY_WORKERS {
            tauri::async_runtime::spawn(self.clone().ready_worker(id, cancel_rx.clone()));
        }
        self.bring_to_front();
    }

    /// Stops a session's work and deletes its cache folder.
    fn retire(&self, s: Session) {
        let _ = s.cancel.send(true);
        let cache = s.cache;
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let _ = tokio::fs::remove_dir_all(cache).await;
        });
    }

    /// App is quitting: stop everything and delete the whole cache.
    pub fn shutdown(&self) {
        if let Some(s) = self.lock().take() {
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

    fn bring_to_front(&self) {
        if let Some(w) = self.app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            // Windows often refuses plain focus requests from background
            // apps; briefly going always-on-top gets around it.
            let _ = w.set_always_on_top(true);
            let _ = w.set_focus();
            let _ = w.set_always_on_top(false);
        }
    }

    // ------------------------------------------------------------ commands

    pub fn prioritize(&self, id: u32) {
        let mut g = self.lock();
        if let Some(s) = g.as_mut() {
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
    pub fn request_save(self: &Arc<Self>, ids: Option<Vec<u32>>) {
        let mut views = vec![];
        let mut now = vec![];
        let sid;
        {
            let mut g = self.lock();
            let Some(s) = g.as_mut() else { return };
            sid = s.id;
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
            tauri::async_runtime::spawn(self.clone().save_item(sid, id));
        }
    }

    async fn save_item(self: Arc<Self>, sid: u64, id: u32) {
        let _guard = self.save_lock.lock().await;
        let Some((file, modified, ext)) = self.update(sid, id, |i| {
            i.file.clone().map(|f| (f, i.modified, i.output_name().rsplit('.').next().unwrap_or("mp4").to_string()))
        }).flatten() else {
            return;
        };
        let core = self.clone();
        let res = tokio::task::spawn_blocking(move || {
            let dest = core.library.destination(modified, &ext);
            library::place(&file, &dest, modified).map(|_| dest)
        })
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)));
        self.finish_save(sid, id, res);
    }

    fn finish_save(&self, sid: u64, id: u32, res: std::io::Result<PathBuf>) {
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
                let _ = self.app.emit("notice", Notice::SaveFailed);
            }
            _ => {}
        }
    }

    /// Copies a file TrailMix couldn't open straight off the card.
    pub async fn save_original(self: &Arc<Self>, id: u32) -> Result<(), String> {
        let (sid, src, modified, ext) = {
            let mut g = self.lock();
            let s = g.as_mut().ok_or("no card")?;
            if !s.present {
                return Err("cardMissing".into());
            }
            let (sid, root) = (s.id, s.root.clone());
            let item = s.item(id).ok_or("no such item")?;
            (sid, root.join(&item.rel), item.modified, item.ext.clone())
        };
        let _guard = self.save_lock.lock().await;
        let core = self.clone();
        let res = tokio::task::spawn_blocking(move || {
            let dest = core.library.destination(modified, &ext);
            library::place(&src, &dest, modified).map(|_| dest)
        })
        .await
        .map_err(|e| e.to_string())?;
        let ok = res.is_ok();
        self.finish_save(sid, id, res);
        if ok { Ok(()) } else { Err("failed".into()) }
    }

    /// Deletes the media files TrailMix found (never formats the card).
    /// Errors: "locked" (write-protect switch), "cardMissing", "failed".
    pub async fn erase(self: &Arc<Self>) -> Result<(), String> {
        let (root, files, cache) = {
            let g = self.lock();
            let s = g.as_ref().ok_or("no card")?;
            if !s.present {
                return Err("cardMissing".into());
            }
            let files: Vec<PathBuf> = s.items.iter().map(|i| s.root.join(&i.rel)).collect();
            (s.root.clone(), files, s.cache.clone())
        };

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
                log::error!("erase: card not writable: {e}");
                return Err("failed".into());
            }
        }

        {
            let mut g = self.lock();
            if let Some(s) = g.as_mut() {
                let _ = s.cancel.send(true);
                s.erased = true;
            }
        }
        // Give ffmpeg a moment to let go of the files.
        tokio::time::sleep(Duration::from_millis(600)).await;

        let failures = tokio::task::spawn_blocking(move || {
            files
                .iter()
                .filter(|f| match fs::remove_file(f) {
                    Ok(()) => false,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                    Err(e) => {
                        log::error!("erase {}: {e}", f.display());
                        true
                    }
                })
                .count()
        })
        .await
        .unwrap_or(1);

        {
            let mut g = self.lock();
            if let Some(s) = g.as_mut() {
                s.items.clear();
            }
            self.emit_session(&g);
        }
        let _ = tokio::fs::remove_dir_all(cache).await;
        if failures > 0 { Err("failed".into()) } else { Ok(()) }
    }

    // ------------------------------------------------------------ workers

    fn pick<T>(&self, sid: u64, f: impl FnOnce(&mut Session) -> Option<T>) -> Pick<T> {
        let mut g = self.lock();
        match g.as_mut() {
            Some(s) if s.id == sid && !s.erased => {
                if !s.present {
                    return Pick::Idle;
                }
                match f(s) {
                    Some(job) => Pick::Job(job),
                    None => Pick::Idle,
                }
            }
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
            let outcome = self.check(&src, size, kind, &thumb).await;
            if outcome.is_err() && self.card_gone(sid) {
                self.update(sid, id, |i| i.stage = Stage::Found);
                continue;
            }
            self.update(sid, id, |i| match outcome {
                Ok((recipe, duration, has_thumb)) => {
                    i.duration = duration;
                    i.recipe = Some(recipe);
                    i.thumb = has_thumb.then(|| thumb.clone());
                    if let Some(saved) = i.saved_to.clone() {
                        i.stage = Stage::Ready;
                        i.file = Some(saved);
                    } else {
                        i.stage = Stage::Waiting;
                    }
                }
                Err(problem) => {
                    i.stage = Stage::Failed;
                    i.problem = Some(problem);
                    i.thumb = thumb.is_file().then(|| thumb.clone());
                }
            });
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
    ) -> Result<(Recipe, Option<f64>, bool), Problem> {
        if size == 0 {
            return Err(Problem::Empty);
        }
        if kind == Kind::Photo {
            return match media::thumbnail(&self.tools, src, thumb, None).await {
                Ok(()) => Ok((Recipe::Copy, None, true)),
                Err(e) => {
                    log::warn!("photo thumbnail failed for {}: {e}", src.display());
                    Err(Problem::Damaged)
                }
            };
        }
        let probe = media::probe(&self.tools, src).await.map_err(|e| {
            log::warn!("probe failed for {}: {e}", src.display());
            Problem::Damaged
        })?;
        let ext = src.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let recipe = media::recipe(&probe, &ext).ok_or_else(|| {
            log::warn!("no video stream in {}", src.display());
            Problem::Damaged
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
        let has_thumb = match media::thumbnail(&self.tools, src, thumb, probe.duration).await {
            Ok(()) => true,
            Err(e) => {
                log::warn!("thumbnail failed for {}: {e}", src.display());
                false
            }
        };
        Ok((recipe, probe.duration, has_thumb))
    }

    async fn ready_worker(self: Arc<Self>, sid: u64, mut cancel: watch::Receiver<bool>) {
        loop {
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
                        tauri::async_runtime::spawn(self.clone().save_item(sid, id));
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
