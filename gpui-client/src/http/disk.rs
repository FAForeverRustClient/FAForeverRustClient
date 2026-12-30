//! Persistent cache for public remote pictures. Only this worker touches the
//! directory. Reads bypass the network queue and writes never delay display.
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::header::{self, HeaderMap};
use sha2::{Digest, Sha256};
use tokio::sync::{oneshot, Semaphore};

use super::MAX_BYTES;

pub(crate) const LIMIT: u64 = 128 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const DAY: u64 = 24 * 60 * 60;
const MAX_AGE: u64 = 7 * DAY;
// Absolute expiry (seconds since the epoch) and a SHA-256 digest.
const HEADER: usize = 8 + 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Usage {
    pub bytes: u64,
    pub files: usize,
}

type Job = Box<dyn FnOnce(&mut Store) + Send>;

#[derive(Clone)]
pub(crate) struct DiskCache {
    jobs: mpsc::Sender<Job>,
    writes: Arc<Semaphore>,
}

impl gpui_kit::Global for DiskCache {}

pub(super) struct Miss {
    key: String,
    generation: u64,
}

pub(super) enum Lookup {
    Hit(Vec<u8>, &'static str),
    Miss(Miss),
}

impl DiskCache {
    pub(crate) fn new(dir: PathBuf) -> io::Result<Self> {
        // Bound consecutive foreground jobs while background age checks are
        // pending so a continuous stream of lookups cannot starve Settings
        // cache inspection or first-write cleanup.
        const MAX_JOBS_BEFORE_CHECK: usize = 8;
        let (jobs, receiver) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("faf-picture-cache".into())
            .spawn(move || {
                let mut store = Store::new(dir);
                let mut jobs_since_check = 0usize;
                loop {
                    if !store.has_background_work() {
                        jobs_since_check = 0;
                        let Ok(job) = receiver.recv() else { break };
                        job(&mut store);
                    } else if jobs_since_check >= MAX_JOBS_BEFORE_CHECK {
                        jobs_since_check = 0;
                        store.step_background_work();
                    } else {
                        match receiver.try_recv() {
                            Ok(job) => {
                                jobs_since_check += 1;
                                job(&mut store);
                            }
                            Err(mpsc::TryRecvError::Disconnected) => break,
                            Err(mpsc::TryRecvError::Empty) => {
                                jobs_since_check = 0;
                                store.step_background_work();
                            }
                        }
                    }
                }
            })?;
        Ok(Self {
            jobs,
            // Bound queued writes by bytes, so a burst of small avatars can
            // still be cached without retaining a queue of large downloads.
            writes: Arc::new(Semaphore::new(16 * 1024 * 1024)),
        })
    }

    pub(super) async fn lookup(&self, url: &str) -> Option<Lookup> {
        let key = format!("{:x}.pic", Sha256::digest(url.as_bytes()));
        let (tx, rx) = oneshot::channel();
        self.jobs
            .send(Box::new(move |store| {
                if !tx.is_closed() {
                    let _ = tx.send(store.lookup(key));
                }
            }))
            .ok()?;
        rx.await.ok()
    }

    /// Cheap freshness check used by disk-only warming: checks only the file's
    /// 8-byte expiry header without reading or hashing the whole image body.
    pub(super) async fn has_fresh(&self, url: &str) -> bool {
        let key = format!("{:x}.pic", Sha256::digest(url.as_bytes()));
        let (tx, rx) = oneshot::channel();
        if self
            .jobs
            .send(Box::new(move |store| {
                if !tx.is_closed() {
                    let _ = tx.send(store.has_fresh(&key));
                }
            }))
            .is_err()
        {
            return false;
        }
        rx.await.unwrap_or(false)
    }

    // Ordered with saves and lookups. A retry queued after this cannot read
    // the same corrupt file, even if its original save was still pending.
    pub(super) fn invalidate(&self, url: &str) {
        let key = format!("{:x}.pic", Sha256::digest(url.as_bytes()));
        let _ = self.jobs.send(Box::new(move |store| {
            let _ = store.remove(&key);
        }));
    }

    pub(super) fn save(&self, miss: Miss, expires: u64, body: &[u8]) {
        let Ok(permit) = self
            .writes
            .clone()
            .try_acquire_many_owned(body.len().max(64 * 1024) as u32)
        else {
            return;
        };
        let body = body.to_vec();
        let _ = self.jobs.send(Box::new(move |store| {
            let _permit = permit;
            // A download that began before Clear cannot repopulate the cache.
            if miss.generation == store.generation {
                let _ = store.write(miss.key, expires, &body);
            }
        }));
    }

    pub(crate) async fn inspect(&self, clear: bool) -> Option<Usage> {
        let (tx, rx) = oneshot::channel();
        self.jobs
            .send(Box::new(move |store| {
                if clear {
                    store.generation = store.generation.wrapping_add(1);
                    store.abort_pending_inspect();
                    let _ = tx.send(store.scan(Scan::Clear).ok());
                } else {
                    store.start_inspect(tx);
                }
            }))
            .ok()?;
        rx.await.ok().flatten()
    }
}

// These URLs identify a unit icon or a particular revision of a file.
// Keep them until eviction or Clear. Avatars and other mutable URLs must
// still refresh, even if they happen to be hosted on the same CDN.
const UNTIL_EVICTED: u64 = u64::MAX;

fn stable_picture(url: &reqwest::Url) -> bool {
    if !super::public_url(url) || url.port().is_some() {
        return false;
    }
    match url.host_str() {
        Some("faforever.github.io") => {
            url.path().starts_with("/fa/assets/icons/") && url.path().ends_with(".png")
        }
        Some("raw.githubusercontent.com") => url
            .path()
            .split('/')
            .nth(3)
            .is_some_and(|rev| rev.len() == 40 && rev.bytes().all(|b| b.is_ascii_hexdigit())),
        _ => false,
    }
}

// Conservative subset of HTTP caching for the image GETs. Never save a
// response that needs validation. Expired entries follow the normal GET path.
pub(super) fn expiry(headers: &HeaderMap, url: &reqwest::Url, now: u64) -> Option<u64> {
    if headers.contains_key(header::SET_COOKIE)
        || headers.contains_key(header::PRAGMA)
        || !headers
            .get(header::CONTENT_TYPE)?
            .to_str()
            .ok()?
            .starts_with("image/")
    {
        return None;
    }
    // A cached request carries no headers but the user agent and
    // accept-encoding (see `ImageClient::send`), never credentials or an
    // origin, so a response varying on those fits every later request too.
    // `raw.githubusercontent.com` sends `Vary: Authorization,Accept-Encoding,
    // Origin` as one comma-separated value.
    for value in headers.get_all(header::VARY) {
        for name in value.to_str().ok()?.split(',') {
            let name = name.trim();
            if !(name.is_empty()
                || name.eq_ignore_ascii_case("accept-encoding")
                || name.eq_ignore_ascii_case("authorization")
                || name.eq_ignore_ascii_case("origin"))
            {
                return None;
            }
        }
    }
    let mut lifetime = None;
    let mut must_revalidate = false;
    for value in headers.get_all(header::CACHE_CONTROL) {
        for directive in value.to_str().ok()?.split(',') {
            let (name, value) = directive.split_once('=').unwrap_or((directive, ""));
            match name.trim().to_ascii_lowercase().as_str() {
                "private" | "no-store" | "no-cache" => return None,
                "must-revalidate" => must_revalidate = true,
                "max-age" if lifetime.is_none() => {
                    lifetime = Some(value.trim().trim_matches('"').parse::<u64>().ok()?);
                }
                "max-age" => return None,
                _ => {}
            }
        }
    }
    if lifetime.is_none() && headers.contains_key(header::EXPIRES) {
        return None;
    }
    let age = match headers.get(header::AGE) {
        Some(value) => value.to_str().ok()?.parse::<u64>().ok()?,
        None => 0,
    };
    if lifetime != Some(0) && !must_revalidate && stable_picture(url) {
        return Some(UNTIL_EVICTED);
    }
    let remaining = lifetime.unwrap_or(DAY).saturating_sub(age).min(MAX_AGE);
    (remaining > 0).then(|| now.saturating_add(remaining))
}

pub(super) fn now() -> u64 {
    UNIX_EPOCH.elapsed().unwrap_or_default().as_secs()
}

struct Entry {
    size: u64,
    used: SystemTime,
}

enum IndexState {
    New,
    Ready,
    // Settings can explicitly retry, without every grid cell retrying a
    // failed directory scan in the meantime.
    Unavailable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scan {
    FirstWrite,
    Inspect,
    Clear,
}

struct PendingInspect {
    waiters: Vec<oneshot::Sender<Option<Usage>>>,
    failed: bool,
}

struct Store {
    dir: PathBuf,
    files: HashMap<String, Entry>,
    age_checks: Vec<String>,
    pending_inspect: Option<PendingInspect>,
    bytes: u64,
    index: IndexState,
    generation: u64,
}

impl Store {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            files: HashMap::new(),
            age_checks: Vec::new(),
            pending_inspect: None,
            bytes: 0,
            index: IndexState::New,
            generation: 0,
        }
    }

    fn has_background_work(&self) -> bool {
        !self.age_checks.is_empty() || self.pending_inspect.is_some()
    }

    fn abort_pending_inspect(&mut self) {
        if let Some(pending) = self.pending_inspect.take() {
            for waiter in pending.waiters {
                let _ = waiter.send(None);
            }
        }
    }

    fn start_inspect(&mut self, waiter: oneshot::Sender<Option<Usage>>) {
        if let Some(pending) = &mut self.pending_inspect {
            pending.waiters.push(waiter);
            return;
        }
        match self.scan_directory(Scan::Inspect) {
            Ok(failed) => {
                self.pending_inspect = Some(PendingInspect {
                    waiters: vec![waiter],
                    failed,
                });
                if self.age_checks.is_empty() {
                    self.finish_inspect();
                }
            }
            Err(_) => {
                let _ = waiter.send(None);
            }
        }
    }

    fn step_background_work(&mut self) {
        if !self.age_checks.is_empty() {
            self.check_one_old_file();
        }
        if self.age_checks.is_empty() && self.pending_inspect.is_some() {
            self.finish_inspect();
        }
    }

    fn finish_inspect(&mut self) {
        let Some(pending) = self.pending_inspect.take() else {
            return;
        };
        let room_err = self.make_room(0, 0).is_err();
        let usage = if pending.failed || room_err {
            self.index = IndexState::Unavailable;
            None
        } else {
            self.index = IndexState::Ready;
            Some(Usage {
                bytes: self.bytes,
                files: self.files.len(),
            })
        };
        for waiter in pending.waiters {
            let _ = waiter.send(usage);
        }
    }

    // Only touch files owned by this format. A crash can leave one unfinished
    // write. No game files or other cache directories are traversed.
    fn scan_directory(&mut self, mode: Scan) -> io::Result<bool> {
        self.index = IndexState::Unavailable;
        self.files.clear();
        self.age_checks.clear();
        self.bytes = 0;
        fs::create_dir_all(&self.dir)?;
        if !fs::symlink_metadata(&self.dir)?.is_dir() {
            return Err(io::Error::other("invalid picture cache directory"));
        }
        let mut failed = false;
        for item in fs::read_dir(&self.dir)? {
            let item = item?;
            let Ok(key) = item.file_name().into_string() else {
                continue;
            };
            if !item.file_type()?.is_file() {
                continue;
            }
            if key == "pending.tmp" {
                failed |= fs::remove_file(item.path()).is_err();
                continue;
            }
            if !key
                .strip_suffix(".pic")
                .is_some_and(|stem| stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                continue;
            }
            let metadata = item.metadata()?;
            let used = metadata.modified()?;
            let size = metadata.len();
            let discard =
                mode == Scan::Clear || size <= HEADER as u64 || size > (MAX_BYTES + HEADER) as u64;
            if !discard && used.elapsed().unwrap_or_default().as_secs() >= MAX_AGE {
                // Defer 8-byte header checks for both first-write indexing and
                // Settings inspection so queued image reads run between checks.
                self.age_checks.push(key.clone());
            }
            if discard {
                if fs::remove_file(item.path()).is_ok() {
                    continue;
                }
                failed = true;
            }
            self.files.insert(key, Entry { size, used });
            self.bytes += size;
        }
        // Inspection must reclaim expired entries before evicting valid
        // older icons. Concurrent writes still enforce both caps themselves.
        if mode != Scan::Inspect {
            self.make_room(0, 0)?;
        }
        self.index = IndexState::Ready;
        Ok(failed)
    }

    fn scan(&mut self, mode: Scan) -> io::Result<Usage> {
        let mut failed = self.scan_directory(mode)?;
        if mode == Scan::Inspect {
            while !self.age_checks.is_empty() {
                if !self.check_one_old_file() {
                    failed = true;
                }
            }
            self.make_room(0, 0)?;
        }
        if failed {
            self.index = IndexState::Unavailable;
            return Err(io::Error::other("could not remove a cached picture"));
        }
        self.index = IndexState::Ready;
        Ok(Usage {
            bytes: self.bytes,
            files: self.files.len(),
        })
    }

    fn check_one_old_file(&mut self) -> bool {
        let Some(key) = self.age_checks.pop() else {
            return true;
        };
        // A hit, eviction or replacement may have intervened. Lookups still
        // validate the full file, including its expiry, before returning it.
        if self
            .files
            .get(&key)
            .is_some_and(|entry| entry.used.elapsed().unwrap_or_default().as_secs() >= MAX_AGE)
            && !kept_across_restarts(&self.dir.join(&key))
            && self.remove(&key).is_err()
        {
            if let Some(pending) = &mut self.pending_inspect {
                pending.failed = true;
            }
            return false;
        }
        true
    }

    fn remove(&mut self, key: &str) -> io::Result<()> {
        match fs::remove_file(self.dir.join(key)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        if let Some(entry) = self.files.remove(key) {
            self.bytes -= entry.size;
        }
        Ok(())
    }

    fn make_room(&mut self, bytes: u64, files: usize) -> io::Result<()> {
        // A locked file still counts against both limits. Skip it for this
        // pass only, so the next write can retry it once the lock is gone.
        let mut blocked = HashSet::new();
        let mut last_error = None;
        while self.bytes + bytes > LIMIT || self.files.len() + files > MAX_FILES {
            let Some(oldest) = self
                .files
                .iter()
                .filter(|(key, _)| !blocked.contains(*key))
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone())
            else {
                return Err(
                    last_error.unwrap_or_else(|| io::Error::other("picture exceeds disk limit"))
                );
            };
            if let Err(error) = self.remove(&oldest) {
                blocked.insert(oldest);
                last_error = Some(error);
            }
        }
        Ok(())
    }

    fn has_fresh(&self, key: &str) -> bool {
        if matches!(self.index, IndexState::Ready) && !self.files.contains_key(key) {
            return false;
        }
        let path = self.dir.join(key);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        let size = meta.len();
        if size <= HEADER as u64 || size > (MAX_BYTES + HEADER) as u64 {
            return false;
        }
        let Ok(mut file) = File::open(&path) else {
            return false;
        };
        let mut expiry = [0u8; 8];
        if file.read_exact(&mut expiry).is_err() {
            return false;
        }
        let expires = u64::from_le_bytes(expiry);
        let time = now();
        expires > time && (expires == UNTIL_EVICTED || expires <= time + MAX_AGE)
    }

    fn lookup(&mut self, key: String) -> Lookup {
        if matches!(self.index, IndexState::New) {
            // Fast path during startup: open the requested cache file directly
            // without stalling behind a full directory walk of up to 4,096
            // cached files. The directory scan runs lazily before the first
            // write or explicit inspect.
            let path = self.dir.join(&key);
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.is_file() {
                    let size = meta.len();
                    if size > HEADER as u64 && size <= (MAX_BYTES + HEADER) as u64 {
                        if let Some((body, mime)) = read_picture(path.clone(), size) {
                            return Lookup::Hit(body, mime);
                        }
                    }
                    let _ = fs::remove_file(path);
                }
            }
            return Lookup::Miss(Miss {
                key,
                generation: self.generation,
            });
        }
        if let Some(entry) = self.files.get_mut(&key) {
            if let Some((body, mime)) = read_picture(self.dir.join(&key), entry.size) {
                entry.used = SystemTime::now();
                return Lookup::Hit(body, mime);
            }
            let _ = self.remove(&key);
        }
        Lookup::Miss(Miss {
            key,
            generation: self.generation,
        })
    }

    fn write(&mut self, key: String, expires: u64, body: &[u8]) -> io::Result<()> {
        if matches!(self.index, IndexState::New) {
            let _ = self.scan(Scan::FirstWrite);
        }
        if !matches!(self.index, IndexState::Ready)
            || expires <= now()
            || self.files.contains_key(&key)
            || body.len() > MAX_BYTES
            || image::ImageReader::new(std::io::Cursor::new(body))
                .with_guessed_format()
                .ok()
                .and_then(|reader| reader.into_dimensions().ok())
                .is_none()
        {
            return Ok(());
        }
        let size = (body.len() + HEADER) as u64;
        self.make_room(size, 1)?;
        let temp = self.dir.join("pending.tmp");
        let result = (|| {
            let mut file = File::create_new(&temp)?;
            let expiry = expires.to_le_bytes();
            file.write_all(&expiry)?;
            file.write_all(
                &Sha256::new()
                    .chain_update(expiry)
                    .chain_update(body)
                    .finalize(),
            )?;
            file.write_all(body)?;
            drop(file);
            fs::rename(&temp, self.dir.join(&key))
        })();
        if let Err(error) = result {
            let _ = fs::remove_file(temp);
            return Err(error);
        }
        self.files.insert(
            key,
            Entry {
                size,
                used: SystemTime::now(),
            },
        );
        self.bytes += size;
        Ok(())
    }
}

// Ordinary entries cannot outlive MAX_AGE. Check only the first eight
// bytes of older files here. A full digest check still precedes every hit.
fn kept_across_restarts(path: &std::path::Path) -> bool {
    let mut bytes = [0; 8];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut bytes))
        .is_ok()
        && u64::from_le_bytes(bytes) == UNTIL_EVICTED
}

fn read_picture(path: PathBuf, size: u64) -> Option<(Vec<u8>, &'static str)> {
    let mut file = File::open(path).ok()?;
    let mut header = [0; HEADER];
    file.read_exact(&mut header).ok()?;
    let expires = u64::from_le_bytes(header[..8].try_into().ok()?);
    let time = now();
    if expires != UNTIL_EVICTED && (expires <= time || expires > time + MAX_AGE) {
        return None;
    }
    let mut body =
        Vec::with_capacity(size.saturating_sub(HEADER as u64).min(MAX_BYTES as u64) as usize);
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut body)
        .ok()?;
    if body.len() > MAX_BYTES || (body.len() + HEADER) as u64 != size {
        return None;
    }
    let digest = Sha256::new()
        .chain_update(&header[..8])
        .chain_update(&body)
        .finalize();
    if digest[..] != header[8..] {
        return None;
    }
    let mime = image::guess_format(&body).ok()?.to_mime_type();
    Some((body, mime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{HttpClient, ImageClient, PICTURE_SLOTS};

    const URL: &str = "https://pictures.example/thumb.png";
    const PNG: &[u8] = include_bytes!("../../../ui/public/flags/de.png");

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
    }

    async fn miss(cache: &DiskCache, url: &str) -> Miss {
        let Some(Lookup::Miss(miss)) = cache.lookup(url).await else {
            panic!("expected cache miss")
        };
        miss
    }

    #[test]
    fn picture_survives_restart_and_bypasses_network_slots() {
        let dir = tempfile::tempdir().unwrap();
        let rt = runtime();
        {
            let cache = DiskCache::new(dir.path().into()).unwrap();
            cache.save(rt.block_on(miss(&cache, URL)), now() + DAY, PNG);
            assert_eq!(
                rt.block_on(cache.inspect(false)),
                Some(Usage {
                    bytes: (PNG.len() + HEADER) as u64,
                    files: 1,
                })
            );
        }
        let cache = DiskCache::new(dir.path().into()).unwrap();
        let client = ImageClient::new(Some(cache.clone())).unwrap();
        rt.block_on(async {
            let Some(Lookup::Hit(bytes, mime)) = cache.lookup(URL).await else {
                panic!("restart missed")
            };
            assert_eq!(bytes, PNG);
            assert_eq!(mime, "image/png");
            let _busy = client
                .scheduler
                .slots
                .acquire_many(PICTURE_SLOTS as u32)
                .await
                .unwrap();
            let response = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                client.get(URL, ().into(), true),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(response.headers()["content-type"], "image/png");
        });
    }

    #[test]
    fn a_saved_picture_is_checked_again_before_it_is_handed_out() {
        // A file saved by a client that took any picture it could measure.
        let dir = tempfile::tempdir().unwrap();
        let cache = DiskCache::new(dir.path().into()).unwrap();
        let client = ImageClient::new(Some(cache.clone())).unwrap();
        runtime().block_on(async {
            let huge = crate::http::guard::tests::gif(4096, 5);
            cache.save(miss(&cache, URL).await, now() + DAY, &huge);
            assert!(matches!(cache.lookup(URL).await, Some(Lookup::Hit(..))));
            let refused = client.get(URL, ().into(), true).await.err().unwrap();
            assert!(refused.to_string().contains("unpacked"), "{refused}");
        });
    }

    #[test]
    fn clear_keeps_other_files_and_rejects_late_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("unrelated");
        fs::write(&other, "keep").unwrap();
        let cache = DiskCache::new(dir.path().into()).unwrap();
        runtime().block_on(async {
            let late = miss(&cache, "https://pictures.example/late.png").await;
            cache.save(miss(&cache, URL).await, now() + DAY, PNG);
            assert_eq!(cache.inspect(false).await.unwrap().files, 1);
            assert_eq!(cache.inspect(true).await, Some(Usage::default()));
            cache.save(late, now() + DAY, PNG);
            assert_eq!(cache.inspect(false).await, Some(Usage::default()));
            assert_eq!(fs::read(&other).unwrap(), b"keep");
            cache.save(miss(&cache, URL).await, now() + DAY, PNG);
            assert!(matches!(cache.lookup(URL).await, Some(Lookup::Hit(..))));
        });
    }

    #[test]
    fn failed_decode_evicts_even_a_pending_save_before_retry() {
        let dir = tempfile::tempdir().unwrap();
        runtime().block_on(async {
            let cache = DiskCache::new(dir.path().into()).unwrap();
            let pending = miss(&cache, URL).await;
            cache.save(pending, now() + DAY, PNG);
            cache.invalidate(URL);
            miss(&cache, URL).await;
            assert_eq!(cache.inspect(false).await.unwrap().files, 0);
        });
    }

    #[test]
    fn expired_corrupt_and_invalid_pictures_miss() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::new(dir.path().into());
        let key = format!("{:x}.pic", Sha256::digest(URL));
        store.scan(Scan::Inspect).unwrap();
        store.write(key.clone(), now() + DAY, &PNG[..8]).unwrap();
        assert!(!dir.path().join(&key).exists());
        store.write(key.clone(), now() - 1, PNG).unwrap();
        store
            .write(key.clone(), now() + DAY, b"not an image")
            .unwrap();
        assert_eq!(store.bytes, 0);
        let path = dir.path().join(&key);
        for at in [0, HEADER + 10] {
            store.write(key.clone(), now() + DAY, PNG).unwrap();
            let mut record = fs::read(&path).unwrap();
            if at == 0 {
                record[..8].fill(0);
            } else {
                record[at] ^= 1;
            }
            fs::write(&path, record).unwrap();
            assert!(matches!(store.lookup(key.clone()), Lookup::Miss(_)));
            assert!(!path.exists());
            assert_eq!(store.bytes, 0);
        }
    }

    #[test]
    fn unavailable_cache_falls_back_and_refresh_can_retry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pictures");
        fs::write(&path, "occupied").unwrap();
        let cache = DiskCache::new(path.clone()).unwrap();
        runtime().block_on(async {
            let first = miss(&cache, URL).await;
            cache.save(first, now() + DAY, PNG);
            assert!(cache.inspect(false).await.is_none());
            assert_eq!(fs::read(&path).unwrap(), b"occupied");
            fs::remove_file(&path).unwrap();
            assert_eq!(cache.inspect(false).await, Some(Usage::default()));
            cache.save(miss(&cache, URL).await, now() + DAY, PNG);
            assert!(matches!(cache.lookup(URL).await, Some(Lookup::Hit(..))));
        });
    }

    #[test]
    fn disk_eviction_skips_blocked_files_without_losing_their_size() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::new(dir.path().into());
        store.scan(Scan::Inspect).unwrap();
        for key in ["old", "new"] {
            store.write(key.to_string(), now() + DAY, PNG).unwrap();
        }
        store.files.get_mut("old").unwrap().used = UNIX_EPOCH;
        // A directory makes remove_file fail reliably on every platform.
        let path = dir.path().join("old");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let size = (PNG.len() + HEADER) as u64;
        store.make_room(LIMIT - size, 1).unwrap();
        assert_eq!(store.bytes, size);
        assert!(!dir.path().join("new").exists());
        assert!(store.make_room(0, MAX_FILES).is_err());
        assert!(store.files.contains_key("old"));
        assert_eq!(store.bytes, size);
        fs::remove_dir(path).unwrap();
        store.make_room(0, MAX_FILES).unwrap();
        assert!(store.files.is_empty());
        assert_eq!(store.bytes, 0);
    }

    #[test]
    fn disk_limits_evict_cold_entries_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::new(dir.path().into());
        store.scan(Scan::Inspect).unwrap();
        for key in ["old", "new", "hot"] {
            store.write(key.to_string(), now() + DAY, PNG).unwrap();
        }
        store.files.get_mut("hot").unwrap().used = UNIX_EPOCH;
        store.files.get_mut("old").unwrap().used = UNIX_EPOCH + std::time::Duration::from_secs(1);
        assert!(matches!(store.lookup("hot".into()), Lookup::Hit(..)));
        let size = (PNG.len() + HEADER) as u64;
        store.make_room(LIMIT - 2 * size, 1).unwrap();
        assert!(!dir.path().join("old").exists());
        assert_eq!(store.bytes, 2 * size);
        store.make_room(0, MAX_FILES - 1).unwrap();
        assert_eq!(store.files.len(), 1);
        assert_eq!(store.bytes, size);
    }

    #[test]
    fn cache_policy_honors_freshness_and_private_responses() {
        let plain: reqwest::Url = URL.parse().unwrap();
        let mut headers = HeaderMap::new();
        assert_eq!(expiry(&headers, &plain, 0), None);
        headers.insert(header::CONTENT_TYPE, "image/png".parse().unwrap());
        assert_eq!(expiry(&headers, &plain, 0), Some(DAY));
        for value in [
            "private",
            "public, NO-STORE",
            "no-cache",
            "max-age=0",
            "max-age=bad",
        ] {
            headers.insert(header::CACHE_CONTROL, value.parse().unwrap());
            assert_eq!(expiry(&headers, &plain, 0), None);
        }
        headers.insert(header::CACHE_CONTROL, "max-age=9999999".parse().unwrap());
        assert_eq!(expiry(&headers, &plain, 0), Some(MAX_AGE));
        headers.insert(header::CACHE_CONTROL, "public, max-age=60".parse().unwrap());
        headers.insert(header::AGE, "20".parse().unwrap());
        assert_eq!(expiry(&headers, &plain, 100), Some(140));
        headers.insert(header::VARY, "Cookie".parse().unwrap());
        assert_eq!(expiry(&headers, &plain, 0), None);
        headers.remove(header::VARY);
        headers.insert(header::SET_COOKIE, "id=example".parse().unwrap());
        assert_eq!(expiry(&headers, &plain, 0), None);
        for url in [
            "https://example.org/a?sig=example",
            "https://user@example.org/a",
        ] {
            assert!(!crate::http::public_url(&url.parse().unwrap()));
        }
    }

    #[test]
    fn first_write_defers_age_checks_without_serving_expired_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::new(dir.path().into());
        let key = |n: u32| format!("{n:064x}.pic");
        store.write(key(0), UNTIL_EVICTED, PNG).unwrap();
        for n in 1..=2 {
            let expiry = 0u64.to_le_bytes();
            let digest = Sha256::new()
                .chain_update(expiry)
                .chain_update(PNG)
                .finalize();
            fs::write(
                dir.path().join(key(n)),
                [&expiry[..], &digest[..], PNG].concat(),
            )
            .unwrap();
        }
        for n in 0..=2 {
            File::options()
                .write(true)
                .open(dir.path().join(key(n)))
                .unwrap()
                .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(DAY))
                .unwrap();
        }
        let mut reopened = Store::new(dir.path().into());
        reopened.write(key(3), now() + DAY, PNG).unwrap();
        assert_eq!(reopened.age_checks.len(), 3);
        assert!(matches!(reopened.lookup(key(1)), Lookup::Miss(_)));
        reopened.write(key(1), now() + DAY, PNG).unwrap();
        while !reopened.age_checks.is_empty() {
            reopened.check_one_old_file();
        }
        assert!(!dir.path().join(key(2)).exists());
        assert_eq!(reopened.bytes, 3 * (HEADER + PNG.len()) as u64);
        for n in [0, 1, 3] {
            assert!(matches!(reopened.lookup(key(n)), Lookup::Hit(bytes, _) if bytes == PNG));
        }
        reopened.scan(Scan::FirstWrite).unwrap();
        assert_eq!(reopened.age_checks.len(), 1);
        assert_eq!(reopened.scan(Scan::Clear).unwrap(), Usage::default());
        assert!(reopened.age_checks.is_empty());
    }

    fn write_raw_pic(dir: &std::path::Path, key: &str, expires: u64, body: &[u8], age_secs: u64) {
        let expiry = expires.to_le_bytes();
        let digest = Sha256::new()
            .chain_update(expiry)
            .chain_update(body)
            .finalize();
        let path = dir.join(key);
        fs::write(&path, [&expiry[..], &digest[..], body].concat()).unwrap();
        if age_secs > 0 {
            let stamp = SystemTime::now() - std::time::Duration::from_secs(age_secs);
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(stamp)
                .unwrap();
        }
    }

    #[test]
    fn inspection_reclaims_expired_entries_before_evicting_stable_icons() {
        let dir = tempfile::tempdir().unwrap();
        // Sparse files with valid sizes and headers exceed the byte limit
        // by a few headers. The oldest entry is a permanent icon.
        let count = LIMIT / MAX_BYTES as u64;
        for i in 0..count {
            let path = dir.path().join(format!("{i:064x}.pic"));
            let mut file = File::create(path).unwrap();
            let expiry = if i == 1 { 0 } else { UNTIL_EVICTED };
            file.write_all(&expiry.to_le_bytes()).unwrap();
            file.set_len((MAX_BYTES + HEADER) as u64).unwrap();
            file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(DAY * (i + 1)))
                .unwrap();
        }
        let mut store = Store::new(dir.path().into());
        let (tx, mut rx) = oneshot::channel();
        store.start_inspect(tx);
        while store.has_background_work() {
            store.step_background_work();
        }
        let usage = rx.try_recv().unwrap().unwrap();
        assert_eq!(usage.files, count as usize - 1);
        assert!(store.files.contains_key(&format!("{:064x}.pic", 0)));
        assert!(!store.files.contains_key(&format!("{:064x}.pic", 1)));
    }

    #[test]
    fn cooperative_inspect_handles_mixed_entries_concurrent_saves_repeated_inspect_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        let rt = runtime();
        let age_8d = 8 * DAY;
        let permanent_url = "https://faforever.github.io/fa/assets/icons/perm.png";
        let fresh_url = "https://content.faforever.com/fresh.png";
        let late_url = "https://content.faforever.com/late-after-clear.png";
        let save_during_url = "https://content.faforever.com/saved-during-inspect.png";
        let key_of = |u: &str| format!("{:x}.pic", Sha256::digest(u.as_bytes()));

        // Seed 64 expired old files, 16 permanent old files, 1 fresh file, 1 corrupt old file.
        for i in 0..64u32 {
            write_raw_pic(dir.path(), &format!("{i:064x}.pic"), 0, PNG, age_8d);
        }
        for i in 0..16u32 {
            write_raw_pic(
                dir.path(),
                &format!("{:064x}.pic", 1000 + i),
                UNTIL_EVICTED,
                PNG,
                age_8d,
            );
        }
        write_raw_pic(
            dir.path(),
            &key_of(permanent_url),
            UNTIL_EVICTED,
            PNG,
            age_8d,
        );
        write_raw_pic(dir.path(), &key_of(fresh_url), now() + DAY, PNG, 0);
        // Corrupt header (< 8 bytes, still > HEADER? No, bad digest with old timestamp)
        let bad_key = format!("{:064x}.pic", 9999u32);
        let bad_path = dir.path().join(&bad_key);
        fs::write(&bad_path, vec![0u8; HEADER + PNG.len()]).unwrap();
        File::options()
            .write(true)
            .open(&bad_path)
            .unwrap()
            .set_modified(SystemTime::now() - std::time::Duration::from_secs(age_8d))
            .unwrap();

        let cache = DiskCache::new(dir.path().into()).unwrap();
        rt.block_on(async {
            let save_ticket = miss(&cache, save_during_url).await;

            // Launch two concurrent inspections + concurrent lookup + concurrent save.
            let insp1 = tokio::spawn({
                let c = cache.clone();
                async move { c.inspect(false).await }
            });
            let insp2 = tokio::spawn({
                let c = cache.clone();
                async move { c.inspect(false).await }
            });
            cache.save(save_ticket, now() + DAY, PNG);
            let hit = cache.lookup(fresh_url).await;
            assert!(matches!(hit, Some(Lookup::Hit(ref b, _)) if b == PNG));
            let perm_hit = cache.lookup(permanent_url).await;
            assert!(matches!(perm_hit, Some(Lookup::Hit(ref b, _)) if b == PNG));

            let u1 = insp1.await.unwrap().expect("first inspect usage");
            let u2 = insp2.await.unwrap().expect("second inspect usage");
            // 16 numbered permanent + 1 permanent_url + 1 fresh_url + 1 save_during_url = 19.
            let expected = Usage {
                files: 19,
                bytes: 19 * (HEADER + PNG.len()) as u64,
            };
            assert_eq!(u1, expected);
            assert_eq!(u2, expected);
            assert!(!dir.path().join(&bad_key).exists());

            // Now seed 200 more old expired files and trigger Clear during an active inspect.
            for i in 0..200u32 {
                write_raw_pic(
                    dir.path(),
                    &format!("{:064x}.pic", 5000 + i),
                    0,
                    PNG,
                    age_8d,
                );
            }
            let late_ticket = miss(&cache, late_url).await;
            let stale_inspect = tokio::spawn({
                let c = cache.clone();
                async move { c.inspect(false).await }
            });
            let clear_res = cache.inspect(true).await;
            assert_eq!(clear_res, Some(Usage::default()));
            // Late write from before Clear must be rejected.
            cache.save(late_ticket, now() + DAY, PNG);
            assert_eq!(cache.inspect(false).await, Some(Usage::default()));
            // Stale inspect either completed before Clear or was aborted (None); never returns
            // a bogus count after Clear has already wiped the directory if aborted.
            let stale = stale_inspect.await.unwrap();
            assert!(
                stale.is_none() || stale.is_some_and(|u| u.files <= 19),
                "stale inspect returned unexpected count: {stale:?}"
            );
        });
    }

    #[test]
    fn cooperative_inspect_does_not_starve_under_continuous_lookups() {
        let dir = tempfile::tempdir().unwrap();
        let rt = runtime();
        let age_8d = 8 * DAY;
        let fresh_url = "https://content.faforever.com/hot-lookup.png";
        let fresh_key = format!("{:x}.pic", Sha256::digest(fresh_url.as_bytes()));
        write_raw_pic(dir.path(), &fresh_key, now() + DAY, PNG, 0);
        for i in 0..256u32 {
            write_raw_pic(dir.path(), &format!("{i:064x}.pic"), 0, PNG, age_8d);
        }
        let cache = DiskCache::new(dir.path().into()).unwrap();
        rt.block_on(async {
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let stop_reader = Arc::clone(&stop);
            let reader_cache = cache.clone();
            let reader = tokio::spawn(async move {
                let mut count = 0usize;
                while !stop_reader.load(std::sync::atomic::Ordering::Relaxed) {
                    let hit = reader_cache.lookup(fresh_url).await;
                    assert!(matches!(hit, Some(Lookup::Hit(_, _))));
                    count += 1;
                }
                count
            });
            let usage =
                tokio::time::timeout(std::time::Duration::from_secs(10), cache.inspect(false))
                    .await
                    .expect("inspect starved under continuous lookups")
                    .expect("inspect succeeded");
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let lookups = reader.await.unwrap();
            assert!(lookups > 0);
            assert_eq!(
                usage,
                Usage {
                    files: 1,
                    bytes: (HEADER + PNG.len()) as u64,
                }
            );
        });
    }

    #[cfg(windows)]
    #[test]
    fn cooperative_inspect_reports_failure_when_expired_file_cannot_be_removed() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = tempfile::tempdir().unwrap();
        let rt = runtime();
        let locked_key = format!("{:064x}.pic", 77u32);
        write_raw_pic(dir.path(), &locked_key, 0, PNG, 8 * DAY);
        // Hold the file open with read sharing only (no FILE_SHARE_DELETE) so
        // removing the expired file fails on Windows.
        let _guard = File::options()
            .read(true)
            .share_mode(1)
            .open(dir.path().join(&locked_key))
            .unwrap();
        let cache = DiskCache::new(dir.path().into()).unwrap();
        assert_eq!(rt.block_on(cache.inspect(false)), None);
        drop(_guard);
        // Once unlocked, an explicit retry succeeds and cleans up the file.
        assert_eq!(rt.block_on(cache.inspect(false)), Some(Usage::default()));
    }

    #[test]
    #[ignore = "benchmarks Settings cache inspection lookup latency with 4,096 files"]
    fn benchmark_settings_cache_inspection() {
        let rt = runtime();
        let hot_url = "https://content.faforever.com/bench-hot.png";
        let hot_key = format!("{:x}.pic", Sha256::digest(hot_url.as_bytes()));
        for (label, age_days) in [("fresh_4096", 0u64), ("aged_8d_4096", 8u64)] {
            let dir = tempfile::tempdir().unwrap();
            let age_secs = age_days * DAY;
            write_raw_pic(dir.path(), &hot_key, now() + DAY, PNG, 0);
            for i in 0..4095u32 {
                // Half permanent, half expired on the aged fixture.
                let expires = if age_days == 0 {
                    now() + DAY
                } else if i.is_multiple_of(2) {
                    UNTIL_EVICTED
                } else {
                    0
                };
                write_raw_pic(dir.path(), &format!("{i:064x}.pic"), expires, PNG, age_secs);
            }

            // 1. Measure synchronous Scan::Inspect total duration (baseline behavior).
            let sync_dir = tempfile::tempdir().unwrap();
            write_raw_pic(sync_dir.path(), &hot_key, now() + DAY, PNG, 0);
            for i in 0..4095u32 {
                let expires = if age_days == 0 {
                    now() + DAY
                } else if i.is_multiple_of(2) {
                    UNTIL_EVICTED
                } else {
                    0
                };
                write_raw_pic(
                    sync_dir.path(),
                    &format!("{i:064x}.pic"),
                    expires,
                    PNG,
                    age_secs,
                );
            }
            let mut sync_store = Store::new(sync_dir.path().into());
            let sync_start = std::time::Instant::now();
            let sync_usage = sync_store.scan(Scan::Inspect).unwrap();
            let sync_us = sync_start.elapsed().as_micros();

            // 2. Measure cooperative DiskCache::inspect(false) + concurrent queued lookups.
            let cache = DiskCache::new(dir.path().into()).unwrap();
            let (coop_usage, coop_us, mut lookup_us) = rt.block_on(async {
                let start = std::time::Instant::now();
                let inspect_task = tokio::spawn({
                    let c = cache.clone();
                    async move {
                        let u = c.inspect(false).await;
                        (u, start.elapsed().as_micros())
                    }
                });
                let mut samples = Vec::with_capacity(64);
                for _ in 0..64 {
                    let t0 = std::time::Instant::now();
                    let res = cache.lookup(hot_url).await;
                    assert!(matches!(res, Some(Lookup::Hit(_, _))));
                    samples.push(t0.elapsed().as_micros());
                    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                }
                let (usage, total_us) = inspect_task.await.unwrap();
                (usage.unwrap(), total_us, samples)
            });
            assert_eq!(coop_usage, sync_usage);
            lookup_us.sort_unstable();
            let median = lookup_us[lookup_us.len() / 2];
            let p95 = lookup_us[(lookup_us.len() * 95) / 100];
            let max = *lookup_us.last().unwrap();
            println!(
                "disk_inspect {label} files={} sync_total_us={sync_us} coop_total_us={coop_us} lookup_median_us={median} lookup_p95_us={p95} lookup_max_us={max}",
                coop_usage.files
            );
        }
    }

    #[test]
    fn stable_icons_survive_age_scan_restart_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        let key = format!("{:x}.pic", Sha256::digest(URL));
        let mut store = Store::new(dir.path().into());
        store.scan(Scan::Inspect).unwrap();
        store.write(key.clone(), UNTIL_EVICTED, PNG).unwrap();
        File::options()
            .write(true)
            .open(dir.path().join(&key))
            .unwrap()
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(86400))
            .unwrap();
        let mut reopened = Store::new(dir.path().into());
        assert!(matches!(reopened.lookup(key.clone()), Lookup::Hit(bytes, _) if bytes == PNG));
        assert_eq!(reopened.scan(Scan::Clear).unwrap(), Usage::default());
        assert!(matches!(reopened.lookup(key), Lookup::Miss(_)));
    }

    #[test]
    fn cache_policy_keeps_github_pictures_past_a_restart() {
        let pages: reqwest::Url = "https://faforever.github.io/fa/assets/icons/UEL0201_icon.png"
            .parse()
            .unwrap();
        let raw: reqwest::Url = "https://raw.githubusercontent.com/FAForever/patchnotes/abc/a.png"
            .parse()
            .unwrap();
        let plain: reqwest::Url = URL.parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "image/png".parse().unwrap());
        headers.insert(header::CACHE_CONTROL, "max-age=600".parse().unwrap());
        headers.insert(
            header::EXPIRES,
            "Mon, 01 Jan 2024 00:10:00 GMT".parse().unwrap(),
        );
        headers.insert(header::AGE, "600".parse().unwrap());
        headers.insert(header::VARY, "Accept-Encoding".parse().unwrap());
        assert_eq!(expiry(&headers, &pages, 0), Some(UNTIL_EVICTED));
        let other = "https://faforever.github.io/fa/avatars/player.png"
            .parse()
            .unwrap();
        assert_eq!(expiry(&headers, &other, 0), None);
        headers.insert(
            header::CACHE_CONTROL,
            "must-revalidate, max-age=600".parse().unwrap(),
        );
        assert_eq!(expiry(&headers, &pages, 0), None);
        assert_eq!(expiry(&headers, &plain, 0), None, "other hosts as sent");
        headers.insert(header::CACHE_CONTROL, "max-age=300".parse().unwrap());
        headers.insert(header::AGE, "40".parse().unwrap());
        headers.insert(
            header::VARY,
            "Authorization,Accept-Encoding,Origin".parse().unwrap(),
        );
        assert_eq!(expiry(&headers, &raw, 0), Some(260));
        let pinned = "https://raw.githubusercontent.com/FAForever/fa/0123456789012345678901234567890123456789/a.png".parse().unwrap();
        assert_eq!(expiry(&headers, &pinned, 0), Some(UNTIL_EVICTED));
        assert_eq!(expiry(&headers, &plain, 0), Some(260));
        headers.insert(header::VARY, "Origin, Cookie".parse().unwrap());
        assert_eq!(expiry(&headers, &raw, 0), None);
        headers.insert(header::VARY, "*".parse().unwrap());
        assert_eq!(expiry(&headers, &raw, 0), None);
        headers.remove(header::VARY);
        headers.insert(header::CACHE_CONTROL, "max-age=0".parse().unwrap());
        assert_eq!(expiry(&headers, &raw, 0), None);
        headers.insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
        assert_eq!(expiry(&headers, &pages, 0), None);
    }

    #[test]
    fn lookup_before_scan_serves_cached_file_without_indexing_directory() {
        let dir = tempfile::tempdir().unwrap();
        let key = format!("{:x}.pic", Sha256::digest(URL));
        let mut writer = Store::new(dir.path().into());
        writer.write(key.clone(), now() + DAY, PNG).unwrap();

        let mut reader = Store::new(dir.path().into());
        assert!(matches!(reader.index, IndexState::New));
        assert!(matches!(reader.lookup(key), Lookup::Hit(bytes, "image/png") if bytes == PNG));
        assert!(
            matches!(reader.index, IndexState::New),
            "startup lookup should bypass the full directory scan"
        );
    }
}
