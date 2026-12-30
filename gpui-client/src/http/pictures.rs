//! One remote picture cache across windows. Keep GPUI's decoder, view
//! subscriptions and fallbacks, but release cold entries and their atlas tiles.
use super::Scheduler;
use std::collections::{HashMap, HashSet};
use std::future::{poll_fn, Future};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::*;

const MAX_BYTES: usize = 48 * 1024 * 1024;
const MAX_ENTRIES: usize = 512;
/// Warm LRU cap retained when the window merely loses focus (for example when
/// switching to another monitor or app) so returning and flipping tabs avoids
/// re-decoding recent map previews and avatars from disk.
const BACKGROUND_MAX_BYTES: usize = 24 * 1024 * 1024;
const BACKGROUND_MAX_ENTRIES: usize = 256;

#[derive(Default)]
struct Pictures {
    entries: HashMap<Resource, Entry>,
    frames: HashMap<WindowId, FramePictures>,
    scheduled: bool,
    over_budget: bool,
    scroll: HashMap<(WindowId, &'static str), usize>,
    hits: u64,
    misses: u64,
    warmed: u64,
    pending_warm: usize,
    reused: u64,
    switches: u64,
    switch_time: Duration,
}

impl Global for Pictures {}

#[derive(Default)]
struct FramePictures {
    collecting: bool,
    sources: HashSet<Resource>,
    previous: HashSet<Resource>,
    /// A cached view is on screen this frame ([`expect_cached_part`]).
    cached_part: bool,
    /// That view was built this frame rather than copied from the last one
    /// ([`cached_part_built`]).
    cached_part_built: bool,
    /// What the window showed in the last frame that built the cached view.
    /// A copied view loads none of its pictures, yet still shows them.
    held: HashSet<Resource>,
}

impl FramePictures {
    fn start(&mut self) {
        self.collecting = true;
        self.cached_part = false;
        self.cached_part_built = false;
        std::mem::swap(&mut self.sources, &mut self.previous);
        self.sources.clear();
    }

    fn finish(&mut self) -> (bool, bool) {
        self.collecting = false;
        if !self.cached_part {
            self.held.clear();
        } else if self.cached_part_built {
            self.held.clone_from(&self.sources);
        } else {
            self.sources.extend(self.held.iter().cloned());
        }
        let unpinned = !self.previous.is_subset(&self.sources);
        let changed = unpinned || self.previous.len() != self.sources.len();
        self.previous.clear();
        (changed, unpinned)
    }
}

struct Entry {
    predicted: bool,
    last_used: Instant,
    bytes: Option<usize>,
}

/// The one picture of the website that is an SVG, which are not taken from the
/// network ([`super::guard`]), so the client brings its own copy.
const DISCORD_LOGO: &str = "https://www.faforever.com/images/logos/discord.svg";

fn discord_logo() -> Arc<Image> {
    static LOGO: std::sync::LazyLock<Arc<Image>> = std::sync::LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            include_bytes!("../../assets/news/discord.svg").to_vec(),
        ))
    });
    LOGO.clone()
}

/// Leave local assets, generated pictures and custom sources with their owners.
pub(crate) fn img(source: impl Into<ImageSource>) -> Img {
    match source.into() {
        ImageSource::Resource(Resource::Uri(uri)) if uri.as_ref() == DISCORD_LOGO => {
            gpui_kit::img(discord_logo())
        }
        ImageSource::Resource(source @ Resource::Uri(_)) => {
            gpui_kit::img(move |window: &mut Window, cx: &mut App| load(&source, window, cx))
        }
        other => gpui_kit::img(other),
    }
}

/// A remote picture never drawn larger than `bound` (logical pixels, filled
/// as `ObjectFit::Cover` fills it). A larger picture is scaled down after
/// decoding to what the window's scale needs for that box, so neither the
/// copy kept in memory nor its GPU texture is bigger than what is shown. The
/// download and the disk cache stay those of the plain address.
pub(crate) fn img_within(url: impl Into<SharedString>, bound: Size<Pixels>) -> Img {
    let url: SharedString = url.into();
    gpui_kit::img(move |window: &mut Window, cx: &mut App| {
        let source = Resource::Uri(fitted(&url, bound, window.scale_factor()).into());
        load(&source, window, cx)
    })
}

/// A blurred copy of a remote picture filling its `relative` parent, for the
/// room a whole picture leaves beside itself. GPUI has no blur filter, so the
/// copy is blurred once at a few pixels and the GPU smooths it when it is
/// stretched. Nothing is drawn while it loads or when it fails.
pub(crate) fn backdrop(url: impl Into<SharedString>) -> Img {
    let source = Resource::Uri(blurred(&url.into()).into());
    gpui_kit::img(move |window: &mut Window, cx: &mut App| load(&source, window, cx))
        .absolute()
        .inset_0()
        .size_full()
        .object_fit(ObjectFit::Cover)
}

/// Where a banner's right edge starts to fade, as a share of its width.
const FADE_FROM: f32 = 0.75;
/// The fade's steps. GPUI has no mask, so the picture is drawn in slices.
const FADE_STEPS: usize = 24;
/// A smaller picture is an avatar or an icon somebody put into the briefing,
/// not a banner, and would be a blur at the height of one.
const LEAST_BANNER_HEIGHT: i32 = 100;

/// Where a banner of `picture`'s shape goes in `area`: at its left edge, as
/// tall as the area, or lower and centred when that is wider than `share` of
/// the area's width.
fn banner_bounds(area: Bounds<Pixels>, picture: Size<DevicePixels>, share: f32) -> Bounds<Pixels> {
    let aspect = picture.width.0 as f32 / picture.height.0.max(1) as f32;
    let width = (area.size.height * aspect).min(area.size.width * share);
    let height = width / aspect;
    Bounds::new(
        point(
            area.origin.x,
            area.origin.y + (area.size.height - height) / 2.,
        ),
        size(width, height),
    )
}

/// A remote banner behind a title, filling its `relative` parent: whole, in
/// its own shape, dimmed to `opacity`, its right edge melting into whatever is
/// behind it. The box of an `img` cannot take the picture's shape from a
/// height only the layout knows, so the picture is placed when it is drawn.
pub(crate) fn banner(url: impl Into<SharedString>, share: f32, opacity: f32) -> Div {
    let source = Resource::Uri(url.into().into());
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .children((0..=FADE_STEPS).map(|step| {
            let source = source.clone();
            let shown = 1. - (step as f32 - 0.5).max(0.) / FADE_STEPS as f32;
            div().absolute().inset_0().opacity(opacity * shown).child(
                canvas(
                    |_, _, _| (),
                    move |area, _, window, cx| {
                        let Some(Ok(image)) = load(&source, window, cx) else {
                            return;
                        };
                        let picture = image.size(0);
                        if picture.height.0 < LEAST_BANNER_HEIGHT {
                            return;
                        }
                        let bounds = banner_bounds(area, picture, share);
                        // On whole device pixels: slices that share a pixel
                        // would draw it twice, as a line down the fade.
                        let scale = window.scale_factor();
                        let edge = |step: usize| {
                            let along =
                                FADE_FROM + (1. - FADE_FROM) * step as f32 / FADE_STEPS as f32;
                            let at = f32::from(bounds.left() + bounds.size.width * along);
                            px((at * scale).round() / scale)
                        };
                        let from = if step == 0 {
                            bounds.left()
                        } else {
                            edge(step - 1)
                        };
                        let slice = Bounds::from_corners(
                            point(from, bounds.top()),
                            point(edge(step), bounds.bottom()),
                        );
                        window.with_content_mask(Some(ContentMask { bounds: slice }), |window| {
                            let _ = window.paint_image(
                                bounds,
                                bounds,
                                Corners::default(),
                                image,
                                0,
                                false,
                            );
                        });
                    },
                )
                .size_full(),
            )
        }))
}

// The four Training basics have 1280x720 originals. Use the viewport as
// an upper bound on the grid, even when the column hint has hit its cap.
// Only three possible asset keys per picture across all resizes and DPIs.
fn tile_width(viewport: f32, columns: usize, scale: f32) -> u32 {
    let width = viewport * scale / columns.max(1) as f32;
    if width <= 640. {
        640
    } else if width <= 960. {
        960
    } else {
        1280
    }
}

pub(crate) fn bundled_tile(bytes: &'static [u8], format: ImageFormat, columns: usize) -> Img {
    gpui_kit::img(move |window: &mut Window, cx: &mut App| {
        let width = tile_width(
            window.viewport_size().width.into(),
            columns,
            window.scale_factor(),
        );
        let source = (Bundle(bytes), format, width, width * 9 / 16);
        window.use_asset::<Bundled>(&source, cx)
    })
}

/// A small bundled PNG, filtered down to the pixels it takes on screen.
pub(crate) fn bundled_icon(bytes: &'static [u8], size: f32) -> Img {
    gpui_kit::img(move |window: &mut Window, cx: &mut App| {
        let side = (size * window.scale_factor()).ceil() as u32;
        window.use_asset::<Bundled>(&(Bundle(bytes), ImageFormat::Png, side, side), cx)
    })
    .size(px(size))
    .object_fit(ObjectFit::Contain)
}

/// Keep the original PNG across monitors and enlarge its pixels to fit
/// the 16 logical pixels shared by country flags and game status swords.
pub(crate) fn pixel_icon(bytes: &'static [u8]) -> ImageSource {
    let source = (Bundle(bytes), ImageFormat::Png, u32::MAX, u32::MAX);
    ImageSource::from(move |window: &mut Window, cx: &mut App| {
        let image = window.use_asset::<Bundled>(&source, cx)?;
        Some(image.map(|base| crate::avatar::sharpen(base, 16., 16., window, cx)))
    })
}

/// Bundled bytes by address: they never change, and hashing the address
/// spares hashing the whole picture on every frame.
#[derive(Clone, Copy)]
struct Bundle(&'static [u8]);

impl PartialEq for Bundle {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for Bundle {}

impl std::hash::Hash for Bundle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.as_ptr().hash(state);
        self.0.len().hash(state);
    }
}

struct Bundled;
impl Asset for Bundled {
    type Source = (Bundle, ImageFormat, u32, u32);
    type Output = Result<Arc<RenderImage>, ImageCacheError>;
    fn load(
        (bytes, format, width, height): Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            let image = Image::from_bytes(format, bytes.0.to_vec())
                .to_image_data(renderer)
                .map_err(|error| ImageCacheError::Other(Arc::new(error)))?;
            Ok(shrink(image, (width, height)))
        }
    }
}

const FIT: &str = "#fit=";
const MASK: &str = "#mask=";

/// What is done to a picture once it is decoded.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Finish {
    /// Scaled down to cover this box.
    Within(u32, u32),
    Blurred,
    /// Black outside this part, `[x0, y0, x1, y1]` as shares of its sides.
    Masked([f32; 4]),
}

/// The box that stands for a blurred copy; no real one is empty.
const BLUR: (u32, u32) = (0, 0);
/// The longer side of a blurred copy, in pixels.
const BLUR_SIDE: u32 = 48;

/// The cache key of `url`'s blurred copy.
fn blurred(url: &str) -> String {
    let url = url.split('#').next().unwrap_or_default();
    format!("{url}{FIT}{}x{}", BLUR.0, BLUR.1)
}

/// The first frame of `image`, small and blurred.
fn blur(image: Arc<RenderImage>) -> Arc<RenderImage> {
    let size = image.size(0);
    let (Ok(width), Ok(height)) = (u32::try_from(size.width.0), u32::try_from(size.height.0))
    else {
        return image;
    };
    // BGRA, as in `shrink`.
    let Some(source) = image.as_bytes(0).and_then(|bytes| {
        image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(width, height, bytes)
    }) else {
        return image;
    };
    let longest = width.max(height).max(1);
    let side = |length: u32| (length * BLUR_SIDE / longest).max(1);
    let small = image::imageops::resize(
        &source,
        side(width),
        side(height),
        image::imageops::FilterType::Triangle,
    );
    Arc::new(RenderImage::new(vec![image::Frame::new(
        image::imageops::blur(&small, 2.2),
    )]))
}

/// The cache key of `url` drawn within `bound` at `scale`: the address with
/// the box in device pixels as a fragment, which no request carries.
pub(crate) fn fitted(url: &str, bound: Size<Pixels>, scale: f32) -> String {
    if url.contains('#') {
        return url.to_owned();
    }
    let side = |length: Pixels| (f32::from(length) * scale).ceil().max(1.) as u32;
    format!("{url}{FIT}{}x{}", side(bound.width), side(bound.height))
}

/// The cache key of `url` with everything outside `part` painted black.
pub(crate) fn masked(url: &str, part: [f32; 4]) -> String {
    let url = url.split('#').next().unwrap_or_default();
    let [x0, y0, x1, y1] = part;
    format!("{url}{MASK}{x0},{y0},{x1},{y1}")
}

/// `image` with every pixel outside `part` black, as `mask_outside_bounds` in
/// `faf_app::infra::scmap` does for the pictures the core makes.
fn mask(image: Arc<RenderImage>, [x0, y0, x1, y1]: [f32; 4]) -> Arc<RenderImage> {
    let size = image.size(0);
    let (Ok(width), Ok(height)) = (u32::try_from(size.width.0), u32::try_from(size.height.0))
    else {
        return image;
    };
    let Some(mut picture) = image.as_bytes(0).and_then(|bytes| {
        image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(width, height, bytes.to_vec())
    }) else {
        return image;
    };
    let at = |share: f32, length: u32| (share * length as f32).round() as u32;
    let columns = at(x0, width)..at(x1, width);
    let rows = at(y0, height)..at(y1, height);
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        if !columns.contains(&x) || !rows.contains(&y) {
            // The same bytes in GPUI's BGRA order.
            *pixel = image::Rgba([0, 0, 0, 255]);
        }
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(picture)]))
}

/// The address to fetch for a cache key, and what to do to the picture, if
/// anything.
fn unfitted(source: &Resource) -> (Resource, Option<Finish>) {
    if let Resource::Uri(uri) = source {
        if let Some((url, part)) = uri.rsplit_once(MASK) {
            let shares: Vec<f32> = part
                .split(',')
                .filter_map(|side| side.parse().ok())
                .collect();
            if let Ok(part) = shares.try_into() {
                return (
                    Resource::Uri(url.to_owned().into()),
                    Some(Finish::Masked(part)),
                );
            }
        }
        if let Some((url, fit)) = uri.rsplit_once(FIT) {
            if let Some((width, height)) = fit.split_once('x') {
                if let (Ok(width), Ok(height)) = (width.parse(), height.parse()) {
                    let finish = if (width, height) == BLUR {
                        Finish::Blurred
                    } else {
                        Finish::Within(width, height)
                    };
                    return (Resource::Uri(url.to_owned().into()), Some(finish));
                }
            }
        }
    }
    (source.clone(), None)
}

/// The size `width` by `height` scales down to while it still covers a
/// `bound_width` by `bound_height` box, or `None` when that would save
/// little (under a fifth of the pixels) or nothing.
fn covering(width: u32, height: u32, bound_width: u32, bound_height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let factor = (bound_width as f32 / width as f32).max(bound_height as f32 / height as f32);
    if factor * factor > 0.8 {
        return None;
    }
    // Rounded, but never below the box: float error must not cost a pixel.
    let scaled = |side: u32, bound: u32| {
        ((side as f32 * factor).round() as u32)
            .max(bound)
            .clamp(1, side)
    };
    Some((scaled(width, bound_width), scaled(height, bound_height)))
}

/// `image` scaled down to cover the box, with a smooth filter. Animated
/// pictures keep their frames.
fn shrink(image: Arc<RenderImage>, (bound_width, bound_height): (u32, u32)) -> Arc<RenderImage> {
    if image.frame_count() != 1 {
        return image;
    }
    let size = image.size(0);
    let (Ok(width), Ok(height)) = (u32::try_from(size.width.0), u32::try_from(size.height.0))
    else {
        return image;
    };
    let Some((target_width, target_height)) = covering(width, height, bound_width, bound_height)
    else {
        return image;
    };
    let Some(bytes) = image.as_bytes(0) else {
        return image;
    };
    // GPUI's BGRA order: every channel is filtered alike, so the order holds.
    let Some(source) = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(width, height, bytes)
    else {
        return image;
    };
    let small = image::imageops::resize(
        &source,
        target_width,
        target_height,
        image::imageops::FilterType::Triangle,
    );
    Arc::new(RenderImage::new(vec![image::Frame::new(small)]))
}

pub(crate) fn install(cx: &App) {
    cx.on_window_closed(|cx, id| {
        let queue = cx.try_global::<Scheduler>().cloned();
        let cache = cx.default_global::<Pictures>();
        cache.scroll.retain(|(window, _), _| *window != id);
        let removed = cache.frames.remove(&id).is_some();
        if removed {
            cache.sync_visible(queue.as_ref());
        }
        if removed && cache.over_budget {
            schedule_trim(cx);
        }
    })
    .detach();
}

// Called by window roots even on frames with no pictures. Otherwise a move
// to a text-only tab would pin every picture on the previous tab forever.
pub(crate) fn begin_frame(window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let cache = cx.default_global::<Pictures>();
    let frame = cache.frames.entry(id).or_default();
    if frame.collecting {
        return;
    }
    frame.start();
    cx.defer(move |cx| {
        let queue = cx.try_global::<Scheduler>().cloned();
        let cache = cx.default_global::<Pictures>();
        let Some(frame) = cache.frames.get_mut(&id) else {
            return;
        };
        let (changed, unpinned) = frame.finish();
        if changed {
            cache.sync_visible(queue.as_ref());
        }
        // Recheck pressure on a change of working set, even if all pictures
        // in this frame were hits. A stationary window needs no idle timer.
        if unpinned && cache.over_budget {
            schedule_trim(cx);
        }
    });
}

/// The window shows a cached view this frame (the active tab). Called while
/// the view around it renders, after [`begin_frame`].
pub(crate) fn expect_cached_part(window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    if let Some(frame) = cx.default_global::<Pictures>().frames.get_mut(&id) {
        frame.cached_part = true;
    }
}

/// The cached view is being built this frame, so the pictures it shows are
/// loaded and counted again. Without this call it was copied from the last
/// frame, and the pictures it showed then still count as on screen.
pub(crate) fn cached_part_built(window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    if let Some(frame) = cx.default_global::<Pictures>().frames.get_mut(&id) {
        frame.cached_part_built = true;
    }
}

pub(crate) fn load(
    source: &Resource,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    // Also cover standalone views outside the main shell.
    begin_frame(window, cx);
    let cache = cx.default_global::<Pictures>();
    cache
        .frames
        .entry(window.window_handle().window_id())
        .or_default()
        .sources
        .insert(source.clone());
    if let Some(entry) = cache.entries.get_mut(source) {
        entry.last_used = Instant::now();
        let predicted = std::mem::take(&mut entry.predicted);
        if predicted && entry.bytes.is_none() {
            cache.pending_warm -= 1;
        }
        let result = window.use_asset::<Picture>(source, cx);
        if predicted && matches!(result, Some(Err(_))) {
            // A speculative failure must not suppress the user's actual load.
            cx.remove_asset::<Picture>(source);
            let cache = cx.default_global::<Pictures>();
            cache.entries.get_mut(source).unwrap().bytes = None;
            cache.misses += 1;
            schedule_trim(cx);
            return window.use_asset::<Picture>(source, cx);
        }
        let cache = cx.default_global::<Pictures>();
        cache.reused += u64::from(predicted);
        cache.hits += u64::from(matches!(result, Some(Ok(_))));
        cache.misses += u64::from(predicted && result.is_none());
        return result;
    }
    cache.misses += 1;
    cache.entries.insert(source.clone(), Entry::new(false));
    schedule_trim(cx);
    window.use_asset::<Picture>(source, cx)
}

impl Entry {
    fn new(predicted: bool) -> Self {
        Self {
            predicted,
            last_used: Instant::now(),
            bytes: None,
        }
    }
}

impl Pictures {
    fn sync_visible(&self, queue: Option<&Scheduler>) {
        if let Some(queue) = queue {
            queue.visible(
                // Downloads go by the plain address, without a fit box.
                self.frames
                    .values()
                    .flat_map(|frame| frame.sources.iter().map(|source| unfitted(source).0)),
            );
        }
    }
}

// GPUI wraps raster decoder errors in anyhow (including orientation and
// pixel reads). HTTP failures also use Other, so inspect its source chain.
fn bad_pixels(error: &ImageCacheError) -> bool {
    match error {
        ImageCacheError::Image(_) => true,
        ImageCacheError::Other(error) => error.is::<image::ImageError>(),
        _ => false,
    }
}

// Use GPUI's asset subscriptions and decoder for both demand and speculation.
// Time only active polls, excluding the time asleep waiting for disk or HTTP.
struct Picture;
impl Asset for Picture {
    type Source = Resource;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;
    fn load(source: Resource, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let queue = cx.try_global::<Scheduler>().cloned();
        let (fetch, finish) = unfitted(&source);
        let disk = cx.try_global::<super::DiskCache>().cloned();
        // Both GPUI futures are lazy. Only poll the second after a bad decode.
        let load: std::pin::Pin<Box<dyn Future<Output = Self::Output> + Send + 'static>> =
            Box::pin(ImageAssetLoader::load(fetch.clone(), cx));
        let retry = ImageAssetLoader::load(fetch.clone(), cx);
        async move {
            let mut work = Duration::ZERO;
            let load = async move {
                let mut result = load.await;
                if let (Some(disk), Resource::Uri(url)) = (disk, fetch) {
                    if result.as_ref().is_err_and(bad_pixels) {
                        let key = url
                            .as_ref()
                            .parse::<gpui_kit::http_client::http::Uri>()
                            .map(|uri| uri.to_string())
                            .unwrap_or_else(|_| url.to_string());
                        disk.invalidate(&key);
                        result = retry.await;
                        if result.as_ref().is_err_and(bad_pixels) {
                            disk.invalidate(&key);
                        }
                    }
                }
                result
            };
            let mut load = std::pin::pin!(load);
            let result = poll_fn(|cx| {
                let start = Instant::now();
                let result = load.as_mut().poll(cx);
                work += start.elapsed();
                result
            })
            .await;
            let result = match (result, finish) {
                (Ok(image), Some(finish)) => {
                    let start = Instant::now();
                    let image = match finish {
                        Finish::Within(width, height) => shrink(image, (width, height)),
                        Finish::Blurred => blur(image),
                        Finish::Masked(part) => mask(image, part),
                    };
                    work += start.elapsed();
                    Ok(image)
                }
                (result, _) => result,
            };
            if let Some(queue) = queue.filter(|_| result.is_ok()) {
                queue.decoded(work);
            }
            result
        }
    }
}

const AHEAD: usize = 8;

fn predictable(raw: &str) -> bool {
    gpui_kit::http_client::Url::parse(raw).is_ok_and(|url| {
        super::public_url(&url)
            && url.port().is_none()
            && url
                .host_str()
                .is_some_and(|host| host == "faforever.com" || host.ends_with(".faforever.com"))
    })
}

/// Populate the persistent disk cache for public `faforever.com` pictures
/// whose final display size depends on the viewport (`img_within`). Avoids
/// decoding and storing an unused full-resolution copy in GPUI's picture cache
/// while still overlapping cold network downloads with startup.
pub(crate) fn warm_disk(urls: impl IntoIterator<Item = String>, cx: &mut App) {
    let urls: Vec<String> = urls
        .into_iter()
        .take(16)
        .filter(|url| predictable(url))
        .collect();
    if urls.is_empty() {
        return;
    }
    let client = cx.http_client();
    let disk = cx.try_global::<super::DiskCache>().cloned();
    for url in urls {
        let Ok(request) = gpui_kit::http_client::Request::get(&url)
            .body(gpui_kit::http_client::AsyncBody::empty())
        else {
            continue;
        };
        let cache_key = request.uri().to_string();
        let client = client.clone();
        let disk = disk.clone();
        cx.background_executor()
            .spawn(async move {
                if let Some(disk) = &disk {
                    if disk.has_fresh(&cache_key).await {
                        return;
                    }
                }
                let _ = client.send(request).await;
            })
            .detach();
    }
}

pub(crate) fn warm(urls: impl IntoIterator<Item = String>, cx: &mut App) {
    let cache = cx.default_global::<Pictures>();
    if cache.over_budget || cache.entries.len() >= MAX_ENTRIES {
        return;
    }
    let mut left = (AHEAD - cache.pending_warm).min(MAX_ENTRIES - cache.entries.len());
    if left == 0 {
        return;
    }
    for url in urls.into_iter().take(32) {
        if !predictable(&url) {
            continue;
        }
        let source = Resource::Uri(url.into());
        let cache = cx.default_global::<Pictures>();
        if cache.entries.contains_key(&source) {
            continue;
        }
        cache.entries.insert(source.clone(), Entry::new(true));
        cache.warmed += 1;
        cache.pending_warm += 1;
        let _ = cx.fetch_asset::<Picture>(&source);
        schedule_trim(cx);
        left -= 1;
        if left == 0 {
            break;
        }
    }
}

// Nearest row first in either direction, in display order within the row.
// Clip the last, possibly partial row before asking the view for a URL.
fn next_items(
    visible: Range<usize>,
    columns: usize,
    total: usize,
    previous: Option<usize>,
) -> impl Iterator<Item = usize> {
    let up = previous.is_some_and(|start| start > visible.start);
    (0..visible.len().min(32))
        .map_while(move |offset| {
            if up {
                visible.start.checked_sub(offset + 1)
            } else {
                Some(visible.end + offset)
            }
        })
        .flat_map(move |row| row * columns..((row + 1) * columns).min(total))
}

// Skip the list's single-row measurement pass. Defer speculation until the
// visible rows have submitted their own assets.
pub(crate) fn ahead(
    name: &'static str,
    range: Range<usize>,
    columns: usize,
    total: usize,
    window: &Window,
    cx: &mut App,
    url: impl FnMut(usize) -> Option<String>,
) {
    if range.len() < 2 {
        return;
    }
    let key = (window.window_handle().window_id(), name);
    let cache = cx.default_global::<Pictures>();
    let previous = cache.scroll.insert(key, range.start);
    if previous == Some(range.start) || cache.over_budget || cache.pending_warm >= AHEAD {
        return;
    }
    let urls: Vec<_> = next_items(range, columns, total, previous)
        .take(32)
        .filter_map(url)
        .collect();
    if !urls.is_empty() {
        cx.defer(move |cx| warm(urls, cx));
    }
}

pub(crate) fn tab_drawn(elapsed: Duration, cx: &mut App) {
    let cache = cx.default_global::<Pictures>();
    cache.switches += 1;
    cache.switch_time += elapsed;
}

#[derive(Default)]
pub(crate) struct Snapshot {
    pub hits: u64,
    pub misses: u64,
    pub warmed: u64,
    pub reused: u64,
    pub bytes: usize,
    pub switches: u64,
    pub switch_time: Duration,
}

pub(crate) fn snapshot(cx: &App) -> Snapshot {
    let Some(cache) = cx.try_global::<Pictures>() else {
        return Snapshot::default();
    };
    Snapshot {
        hits: cache.hits,
        misses: cache.misses,
        warmed: cache.warmed,
        reused: cache.reused,
        bytes: cache.entries.values().filter_map(|entry| entry.bytes).sum(),
        switches: cache.switches,
        switch_time: cache.switch_time,
    }
}

fn schedule_trim(cx: &mut App) {
    let cache = cx.default_global::<Pictures>();
    // Batch accounting outside layout and paint. Stop waking once the
    // outstanding loads settle, including entries that scrolled off screen.
    if !cache.scheduled {
        cache.scheduled = true;
        cx.spawn(async move |cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            if !cx.update(trim) {
                break;
            }
        })
        .detach();
    }
}

/// Trim cold decoded pictures down to the warm background LRU cap when the
/// window loses focus without being minimized, keeping recently visited tabs
/// decoded in RAM and GPU memory for fast tab switches on return.
pub(crate) fn trim_background(cx: &mut App) {
    if !cx.has_global::<Pictures>() {
        return;
    }
    cx.update_global::<Pictures, _>(|cache, cx| {
        cache.trim_to(cx, BACKGROUND_MAX_ENTRIES, BACKGROUND_MAX_BYTES);
    });
}

/// Drop every decoded picture that is not currently shown in any window,
/// releasing both RAM and GPU atlas tiles (when the main window is minimized
/// or hidden to the tray).
pub(crate) fn trim_cold(cx: &mut App) {
    if !cx.has_global::<Pictures>() {
        return;
    }
    let released = cx.update_global::<Pictures, _>(|cache, cx| {
        let mut released = Vec::new();
        let cold: Vec<Resource> = cache
            .entries
            .iter()
            .filter(|(key, entry)| {
                entry.bytes.is_some()
                    && !cache
                        .frames
                        .values()
                        .any(|frame| frame.sources.contains(*key))
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in cold {
            cache.entries.remove(&key);
            if let Some(Ok(image)) = cx.fetch_asset::<Picture>(&key) {
                released.push(image);
            }
            cx.remove_asset::<Picture>(&key);
        }
        let remaining = Budget::foreground(
            cache.entries.len(),
            cache.entries.values().filter_map(|e| e.bytes).sum(),
        );
        cache.over_budget = remaining.exceeded();
        released
    });
    for image in released {
        cx.drop_image(image, None);
    }
}

fn trim(cx: &mut App) -> bool {
    cx.update_global::<Pictures, _>(|cache, cx| cache.trim(cx))
}

impl Pictures {
    fn trim(&mut self, cx: &mut App) -> bool {
        // Only the timer owns this flag. An extra trim on focus loss must
        // not let a second timer start while the first one is asleep.
        self.scheduled = self.trim_to(cx, MAX_ENTRIES, MAX_BYTES);
        self.scheduled
    }

    fn trim_to(&mut self, cx: &mut App, max_entries: usize, max_bytes: usize) -> bool {
        let cache = self;
        let mut budget = Budget::with_limits(cache.entries.len(), 0, max_entries, max_bytes);
        let mut pending = false;
        cache.pending_warm = 0;
        for (source, entry) in &mut cache.entries {
            if entry.bytes.is_none() {
                entry.bytes = cx.fetch_asset::<Picture>(source).map(|result| {
                    result.map_or(0, |image| {
                        (0..image.frame_count())
                            .filter_map(|i| image.as_bytes(i))
                            .map(<[u8]>::len)
                            .sum()
                    })
                });
            }
            if let Some(bytes) = entry.bytes {
                budget.bytes += bytes;
            } else {
                pending = true;
                cache.pending_warm += usize::from(entry.predicted);
            }
        }

        let mut released = Vec::new();
        if budget.exceeded() {
            // The limits are soft when the visible set alone exceeds them.
            let cold = cache
                .entries
                .iter()
                .filter(|(key, _)| {
                    !cache
                        .frames
                        .values()
                        .any(|frame| frame.sources.contains(*key))
                })
                .map(|(key, entry)| (entry.last_used, key.clone(), entry.bytes));
            for key in budget.evictions(cold) {
                cache.entries.remove(&key);
                if let Some(Ok(image)) = cx.fetch_asset::<Picture>(&key) {
                    released.push(image);
                }
                cx.remove_asset::<Picture>(&key);
            }
        }
        cache.over_budget = Budget::foreground(budget.count, budget.bytes).exceeded();
        for image in released {
            cx.drop_image(image, None);
        }
        pending
    }
}

struct Budget {
    count: usize,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl Budget {
    fn foreground(count: usize, bytes: usize) -> Self {
        Self::with_limits(count, bytes, MAX_ENTRIES, MAX_BYTES)
    }

    fn with_limits(count: usize, bytes: usize, max_entries: usize, max_bytes: usize) -> Self {
        Self {
            count,
            bytes,
            max_entries,
            max_bytes,
        }
    }

    fn exceeded(&self) -> bool {
        self.count > self.max_entries || self.bytes > self.max_bytes
    }

    fn evictions<K>(&mut self, cold: impl Iterator<Item = (Instant, K, Option<usize>)>) -> Vec<K> {
        // A pending asset owns both its task and the notifications
        // for views awaiting its result. Only finished loads may be dropped.
        let mut candidates: Vec<_> = cold
            .filter_map(|(used, key, size)| Some((used, key, size?)))
            .collect();
        candidates.sort_unstable_by_key(|(used, _, _)| *used);
        let mut evict = Vec::new();
        for (_, key, size) in candidates {
            if !self.exceeded() {
                break;
            }
            if size == 0 && self.count <= self.max_entries {
                continue;
            }
            evict.push(key);
            self.count -= 1;
            self.bytes -= size;
        }
        evict
    }
}

#[cfg(test)]
mod tests {
    use super::{
        blurred, covering, fitted, mask, masked, shrink, tile_width, unfitted, Budget, Finish,
        FramePictures, Resource, BACKGROUND_MAX_BYTES, BACKGROUND_MAX_ENTRIES, MAX_BYTES,
        MAX_ENTRIES,
    };
    use std::time::{Duration, Instant};

    #[test]
    fn a_banner_keeps_its_shape_at_the_height_of_its_title() {
        use super::banner_bounds;
        use gpui_kit::{point, px, size, Bounds, DevicePixels};
        let area = Bounds::new(point(px(10.), px(20.)), size(px(1000.), px(176.)));
        let of = |width: i32, height: i32| {
            banner_bounds(area, size(DevicePixels(width), DevicePixels(height)), 0.78)
        };
        for (width, height) in [(1500, 500), (2000, 531), (1200, 278)] {
            let bounds = of(width, height);
            assert_eq!(bounds.origin, area.origin);
            assert!((f32::from(bounds.size.height) - 176.).abs() < 0.01);
            let aspect = bounds.size.width / bounds.size.height;
            assert!((aspect - width as f32 / height as f32).abs() < 0.01);
        }
        // Too wide for its share: lower instead, and in the middle.
        let wide = of(3000, 500);
        assert!((f32::from(wide.size.width) - 780.).abs() < 0.01);
        assert!((f32::from(wide.origin.y) - 43.).abs() < 0.01);
    }

    #[test]
    fn predict_only_nearby_rows_and_public_faf_urls() {
        use super::{next_items, predictable};
        assert!(next_items(0..5, 1, 11, None).eq(5..10));
        assert!(next_items(5..10, 1, 11, Some(0)).eq([10]));
        assert!(next_items(3..8, 2, 20, Some(5)).eq([4, 5, 2, 3, 0, 1]));
        assert!(next_items(0..2, 3, 10, Some(0)).eq([6, 7, 8, 9]));
        assert!(next_items(6..11, 1, 11, Some(0)).next().is_none());
        assert!(predictable("https://content.faforever.com/image.png"));
        for url in [
            "https://notfaforever.com/image.png",
            "http://content.faforever.com/image.png",
            "https://content.faforever.com/image.png?token=example",
            "https://user@content.faforever.com/image.png",
            "https://example.com/image.png",
        ] {
            assert!(!predictable(url));
        }
    }

    #[test]
    #[ignore = "runs the native GPUI event loop in a separate process"]
    fn headless_warm_uses_one_real_gpui_decode() {
        use crate::http::disk::{DiskCache, Lookup};
        use crate::http::{HttpClient, ImageClient, Scheduler};
        use gpui_kit::WindowingRequest;
        use std::sync::Arc;
        const URL: &str = "https://content.faforever.com/warm-test.png";
        const BAD: &str = "https://content.faforever.com/broken-test.png";
        let dir = tempfile::tempdir().unwrap();
        let disk = DiskCache::new(dir.path().into()).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(async {
                let Some(Lookup::Miss(ticket)) = disk.lookup(URL).await else {
                    panic!("empty directory")
                };
                disk.save(
                    ticket,
                    crate::http::disk::now() + 60,
                    include_bytes!("../../../ui/public/flags/de.png"),
                );
                // Keep a valid PNG header and break the compressed pixel data.
                let Some(Lookup::Miss(ticket)) = disk.lookup(BAD).await else {
                    panic!("empty directory")
                };
                let mut broken = include_bytes!("../../../ui/public/flags/de.png").to_vec();
                let data = broken.windows(4).position(|w| w == b"IDAT").unwrap();
                broken[data + 4] ^= 0xff;
                disk.save(ticket, crate::http::disk::now() + 60, &broken);
                assert_eq!(disk.inspect(false).await.unwrap().files, 2);
            });
        let client = ImageClient::new(Some(disk.clone())).unwrap();
        let _busy = client
            .scheduler
            .slots
            .clone()
            .try_acquire_many_owned(crate::http::PICTURE_SLOTS as u32)
            .unwrap();
        let queue = client.scheduler.clone();
        let completed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done = completed.clone();
        gpui_kit::application()
            .with_windowing(WindowingRequest::Headless)
            .with_http_client(Arc::new(client) as Arc<dyn HttpClient>)
            .run(move |cx| {
                cx.set_global(queue);
                cx.set_global(disk);
                super::warm([URL.to_owned(), URL.to_owned(), BAD.to_owned()], cx);
                cx.spawn(async move |cx| {
                    for _ in 0..200 {
                        cx.background_executor()
                            .timer(Duration::from_millis(10))
                            .await;
                        // Network slots are held. One miss proves the bad file was
                        // evicted and the retry made it to the network queue.
                        if cx.update(|cx| {
                            super::trim(cx);
                            let stats = cx.global::<Scheduler>().snapshot();
                            stats.disk_misses == 1 && stats.decoded == 1
                        }) {
                            break;
                        }
                    }
                    cx.update(|cx| {
                        let stats = super::snapshot(cx);
                        let totals = cx.global::<Scheduler>().snapshot();
                        done.store(
                            stats.bytes > 0
                                && stats.warmed == 2
                                && totals.disk_hits == 2
                                && totals.disk_misses == 1
                                && totals.decoded == 1
                                && totals.downloads == 0,
                            std::sync::atomic::Ordering::Release,
                        );
                        cx.quit();
                    });
                })
                .detach();
            });
        assert!(completed.load(std::sync::atomic::Ordering::Acquire));
    }

    #[test]
    fn fitted_keys_fetch_the_plain_address_and_carry_the_device_box() {
        use gpui_kit::{px, size};
        let url = "https://example.org/story.jpg";
        let key = fitted(url, size(px(640.), px(360.)), 1.5);
        assert_eq!(key, "https://example.org/story.jpg#fit=960x540");
        let (fetch, fit) = unfitted(&Resource::Uri(key.into()));
        assert_eq!(fetch, Resource::Uri(url.into()));
        assert_eq!(fit, Some(Finish::Within(960, 540)));
        // An address with its own fragment is left alone, and a plain one
        // has nothing to fit.
        let own = "https://example.org/a.jpg#top";
        assert_eq!(fitted(own, size(px(10.), px(10.)), 1.), own);
        assert_eq!(unfitted(&Resource::Uri(url.into())).1, None);
        // A blurred copy is a picture of its own from the same download.
        let (fetch, fit) = unfitted(&Resource::Uri(blurred(url).into()));
        assert_eq!(fetch, Resource::Uri(url.into()));
        assert_eq!(fit, Some(Finish::Blurred));
        // So is one that is black outside its map's playable part.
        let part = [0.0078125, 0.234375, 0.9921875, 0.7734375];
        let (fetch, finish) = unfitted(&Resource::Uri(masked(url, part).into()));
        assert_eq!(fetch, Resource::Uri(url.into()));
        assert_eq!(finish, Some(Finish::Masked(part)));
    }

    #[test]
    fn a_masked_picture_is_black_outside_its_part() {
        use gpui_kit::RenderImage;
        use std::sync::Arc;
        let whole = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        let whole = Arc::new(RenderImage::new(vec![image::Frame::new(whole)]));
        let masked = mask(whole, [0.25, 0.5, 1., 1.]);
        let bytes = masked.as_bytes(0).unwrap();
        let kept = (0..16).filter(|pixel| bytes[pixel * 4] == 10);
        assert_eq!(kept.collect::<Vec<_>>(), [9, 10, 11, 13, 14, 15]);
        assert_eq!(&bytes[..4], &[0, 0, 0, 255]);
    }

    #[test]
    fn training_tiles_cover_wide_and_scaled_windows_with_bounded_keys() {
        assert_eq!(tile_width(3840., 4, 1.), 960);
        assert_eq!(tile_width(1920., 4, 1.5), 960);
        assert_eq!(tile_width(3840., 4, 2.), 1280);
        for width in 400..5000 {
            let size = tile_width(width as f32, 2, 1.25);
            assert!(matches!(size, 640 | 960 | 1280));
            assert!(size as f32 >= (width as f32 * 1.25 / 2.).min(1280.));
        }
    }

    #[test]
    fn pictures_shrink_only_while_they_still_cover_the_box() {
        // A wide picture keeps the box height, a tall one the box width.
        assert_eq!(covering(2048, 1280, 640, 360), Some((640, 400)));
        assert_eq!(covering(1513, 769, 640, 360), Some((708, 360)));
        // Already small enough, or too little to gain.
        assert_eq!(covering(320, 180, 640, 360), None);
        assert_eq!(covering(700, 394, 640, 360), None);
        assert_eq!(covering(0, 10, 640, 360), None);
    }

    #[test]
    fn shrink_keeps_one_frame_at_the_covering_size() {
        use gpui_kit::RenderImage;
        use std::sync::Arc;
        let big = image::RgbaImage::from_pixel(1600, 900, image::Rgba([10, 20, 30, 255]));
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(big)]));
        let small = shrink(image, (400, 225));
        assert_eq!(small.frame_count(), 1);
        let size = small.size(0);
        assert_eq!((size.width.0, size.height.0), (400, 225));
        assert_eq!(&small.as_bytes(0).unwrap()[..4], &[10, 20, 30, 255]);
        // Smaller than the box: the same picture comes back.
        let tiny = Arc::new(RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::new(100, 50),
        )]));
        assert!(Arc::ptr_eq(&shrink(tiny.clone(), (400, 225)), &tiny));
    }

    #[test]
    fn picture_budget_releases_oldest_cold_entries_and_respects_pins() {
        let now = Instant::now();
        let older = now - Duration::from_secs(1);
        let cold = [(now, "recent", Some(10)), (older, "old", Some(20))];
        let mut budget = Budget::foreground(3, MAX_BYTES + 20);
        assert_eq!(budget.evictions(cold.into_iter()), ["old"]);
        assert!(!budget.exceeded());
        let mut budget = Budget::foreground(3, MAX_BYTES + 31);
        assert_eq!(budget.evictions(cold.into_iter()), ["old", "recent"]);
        // The last picture was pinned until the user left the tab.
        assert!(budget.exceeded());
        assert_eq!(
            budget.evictions([(now, "released", Some(MAX_BYTES + 1))].into_iter()),
            ["released"]
        );
        assert!(!budget.exceeded());
    }

    #[test]
    fn background_budget_retains_recent_cold_entries_and_evicts_oldest() {
        let now = Instant::now();
        let older = now - Duration::from_secs(2);
        let oldest = now - Duration::from_secs(5);
        let cold = [
            (now, "recent", Some(10 * 1024 * 1024)),
            (older, "mid", Some(10 * 1024 * 1024)),
            (oldest, "oldest", Some(10 * 1024 * 1024)),
        ];
        let mut budget = Budget::with_limits(
            3,
            30 * 1024 * 1024,
            BACKGROUND_MAX_ENTRIES,
            BACKGROUND_MAX_BYTES,
        );
        assert_eq!(budget.evictions(cold.into_iter()), ["oldest"]);
        assert!(!budget.exceeded());
    }

    #[test]
    fn over_budget_frames_only_recheck_when_pictures_leave() {
        let mut frame = FramePictures::default();
        let url = Resource::Uri("https://example.invalid/map.png".into());
        frame.start();
        frame.sources.insert(url.clone());
        assert_eq!(frame.finish(), (true, false));
        frame.start();
        frame.sources.insert(url);
        assert_eq!(frame.finish(), (false, false));
        frame.start();
        assert_eq!(frame.finish(), (true, true));
        frame.start();
        assert_eq!(frame.finish(), (false, false));
    }

    #[test]
    fn a_copied_tab_keeps_its_pictures_on_screen() {
        let mut frame = FramePictures::default();
        let tab = Resource::Uri("https://example.invalid/map.png".into());
        let rail = Resource::Uri("https://example.invalid/avatar.png".into());
        // The tab is built and loads its picture.
        frame.start();
        frame.cached_part = true;
        frame.cached_part_built = true;
        frame.sources.insert(tab.clone());
        frame.sources.insert(rail.clone());
        frame.finish();
        // Copied from that frame: only the rail loads, the tab's picture
        // still counts as on screen and nothing leaves.
        frame.start();
        frame.cached_part = true;
        frame.sources.insert(rail.clone());
        assert_eq!(frame.finish(), (false, false));
        assert!(frame.sources.contains(&tab));
        // Built again without the picture: it leaves.
        frame.start();
        frame.cached_part = true;
        frame.cached_part_built = true;
        frame.sources.insert(rail.clone());
        assert_eq!(frame.finish(), (true, true));
        // Signed out, no cached tab: nothing is held over.
        frame.start();
        frame.finish();
        assert!(frame.held.is_empty());
    }

    #[test]
    fn pressure_keeps_pending_downloads_until_completion() {
        let now = Instant::now();
        let mut budget = Budget::foreground(MAX_ENTRIES + 2, 0);
        let cold = [(now, "pending", None), (now, "failed", Some(0))];
        assert_eq!(budget.evictions(cold.into_iter()), ["failed"]);
        assert!(budget.exceeded());
        budget.bytes = 128;
        assert_eq!(
            budget.evictions([(now, "finished", Some(128))].into_iter()),
            ["finished"]
        );
        assert!(!budget.exceeded());
    }
}
