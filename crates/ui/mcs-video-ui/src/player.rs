//! Keeps the streams playing that are looked at (src/panels/video/usePlayer.ts): each on a thread of
//! its own, started again after a loss (soon, then less often), and stopped a while after nobody
//! looks, so that an unseen camera doesn't use up the radio link. The newest picture wins.

use mcs_ui::tr;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use egui::{Context, TextureId};
use egui_wgpu::{RenderState, wgpu};
use mcs_net::{ServiceGroup, config};
use mcs_video::{VideoEnd, VideoEndReason, Videos};

use super::mf::Media;
use super::play::{Stop, play};
use super::source::Stream;
use super::{Picture, lost};

const RETRY: [Duration; 4] = [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10)];
/// Played this long: the next loss is tried again soon, like the first.
const STEADY: Duration = Duration::from_secs(10);
/// Not looked at for this long, it stops (a quick look at another tab doesn't interrupt it).
const HIDDEN: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Default, PartialEq)]
pub enum State {
    #[default]
    Connecting,
    Playing,
    /// `again`: MCS tries again by itself.
    Ended {
        end: VideoEnd,
        again: bool,
    },
}

/// A video with a beginning and an end: what its buttons show, and what they ask for.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct File {
    /// Seconds.
    pub at: f64,
    pub length: f64,
    pub paused: bool,
    pub seek: Option<f64>,
}

struct Inner {
    state: State,
    picture: Option<Picture>,
    file: Option<File>,
    /// A button was pressed.
    pressed: bool,
    /// When it was last looked at.
    asked: Instant,
    open: Option<u32>,
    retry: bool,
    stop: bool,
    /// Its thread is gone.
    over: bool,
}

/// Between a stream's thread and the UI.
pub struct Shared {
    pub videos: Arc<Videos>,
    ctx: Context,
    inner: Mutex<Inner>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn wanted(&self) -> bool {
        let i = self.lock();
        !i.stop && i.asked.elapsed() < HIDDEN
    }

    pub fn opened(&self, id: u32) {
        self.lock().open = Some(id);
    }

    pub fn show(&self, p: Picture) {
        let mut i = self.lock();
        i.picture = Some(p);
        i.state = State::Playing;
        drop(i);
        self.ctx.request_repaint();
    }

    fn set(&self, s: State) {
        let mut i = self.lock();
        if s != State::Playing {
            i.file = None;
        }
        i.state = s;
        drop(i);
        self.ctx.request_repaint();
    }

    /// Up to this long; true when a button was pressed.
    pub fn wait(&self, time: Duration) -> bool {
        let i = self.lock();
        let (mut i, _) = self
            .changed
            .wait_timeout_while(i, time, |i| !i.pressed && !i.stop)
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut i.pressed)
    }

    pub fn file(&self, f: File) {
        self.lock().file = Some(f);
    }

    /// The buttons as they are now; a place asked for is told once.
    pub fn take_file(&self) -> File {
        let mut i = self.lock();
        let Some(f) = &mut i.file else { return File::default() };
        let now = *f;
        f.seek = None;
        now
    }

    pub fn is_paused(&self) -> bool {
        self.lock().file.is_some_and(|f| f.paused)
    }

    pub fn file_at(&self, seconds: f64) {
        if let Some(f) = &mut self.lock().file {
            f.at = seconds;
        }
    }

    pub fn file_ended(&self, length: f64) {
        if let Some(f) = &mut self.lock().file {
            (f.at, f.paused) = (length, true);
        }
        self.ctx.request_repaint();
    }

    /// After a loss, a refusal or an error: whether to try again.
    fn wait_to_retry(&self, pause: Option<Duration>, refused: bool) -> bool {
        let since = Instant::now();
        let mut before = allowed();
        while self.wanted() {
            if std::mem::take(&mut self.lock().retry) || pause.is_some_and(|p| since.elapsed() >= p) {
                return true;
            }
            if refused {
                // The question was answered, its group turned on, or MCS is online again.
                let now = allowed();
                if now != before && !now.2 {
                    return true;
                }
                before = now;
            }
            self.wait(Duration::from_millis(200));
        }
        false
    }
}

/// What the network gate decides about video by; the last: the user is being asked.
fn allowed() -> (config::NetworkState, config::GroupSetting, bool) {
    let asked = mcs_net::pending_asks().iter().any(|a| a.group == ServiceGroup::Video);
    (config::state(), config::group_setting(ServiceGroup::Video).value, asked)
}

fn run(shared: &Shared, stream: &Stream) {
    // Held until the thread ends: the decoders need it.
    let _media = Media::start();
    let mut losses = 0;
    while shared.wanted() {
        shared.set(State::Connecting);
        let began = Instant::now();
        let stop = catch_unwind(AssertUnwindSafe(|| play(shared, stream))).unwrap_or_else(|_| {
            log::error!("video: the player panicked");
            Stop::End(lost(tr!("Playing the video failed.")))
        });
        let Stop::End(end) = stop else { return };
        if shared.lock().state == State::Playing && began.elapsed() > STEADY {
            losses = 0;
        }
        let again = end.reason == VideoEndReason::Lost;
        let refused = end.reason == VideoEndReason::NotAllowed;
        shared.set(State::Ended { end, again });
        if !shared.wait_to_retry(again.then(|| *RETRY.get(losses).unwrap_or(&RETRY[3])), refused) {
            return;
        }
        losses += 1;
    }
}

struct Run {
    stream: Stream,
    shared: Arc<Shared>,
    texture: Option<Texture>,
}

struct Texture {
    id: TextureId,
    texture: wgpu::Texture,
    size: [usize; 2],
}

/// A stream as it is now.
pub struct Shown {
    pub state: State,
    /// The last picture, with its size in pixels; only while it plays.
    pub picture: Option<(TextureId, [usize; 2])>,
    pub file: Option<File>,
}

/// The streams being looked at, by id: panels that show the same one share it.
pub struct Players {
    gpu: Option<RenderState>,
    videos: Arc<Videos>,
    runs: HashMap<String, Run>,
}

impl Players {
    /// `gpu`: none in tests. `local`: UDP video from this PC only.
    pub fn new(gpu: Option<RenderState>, local: bool) -> Self {
        Self {
            gpu,
            videos: Arc::new(if local { Videos::local() } else { Videos::default() }),
            runs: HashMap::new(),
        }
    }

    /// Call it in every frame that shows the stream: it plays while it is asked for.
    pub fn watch(&mut self, ctx: &Context, stream: &Stream) -> Shown {
        let run = self.runs.get(&stream.id);
        if run.is_none_or(|r| !r.stream.same_source(stream) || r.shared.lock().over) {
            self.stop(&stream.id);
            // Those nobody looks at any more leave their pictures too.
            let gone: Vec<_> = self.runs.iter().filter(|(_, r)| r.shared.lock().over).map(|(id, _)| id.clone()).collect();
            gone.iter().for_each(|id| self.stop(id));
            self.start(ctx, stream);
        }
        let gpu = &self.gpu;
        let Some(run) = self.runs.get_mut(&stream.id) else {
            return Shown {
                state: State::default(),
                picture: None,
                file: None,
            };
        };
        let mut i = run.shared.lock();
        i.asked = Instant::now();
        let (state, file, new) = (i.state.clone(), i.file, i.picture.take());
        drop(i);
        if let (Some(p), Some(gpu)) = (new, gpu) {
            upload(gpu, &mut run.texture, &p);
        }
        // Without new pictures nothing else draws, and it would seem that nobody looks.
        ctx.request_repaint_after(HIDDEN / 4);
        let picture = run.texture.as_ref().filter(|_| state == State::Playing).map(|t| (t.id, t.size));
        Shown { state, picture, file }
    }

    /// The stream's newest picture and its size, while it has one.
    pub fn texture(&mut self, ctx: &Context, stream: &Stream) -> Option<(TextureId, [usize; 2])> {
        self.watch(ctx, stream).picture
    }

    /// Try again now, not in a while.
    pub fn retry(&self, id: &str) {
        if let Some(r) = self.runs.get(id) {
            let mut i = r.shared.lock();
            (i.retry, i.pressed) = (true, true);
            r.shared.changed.notify_all();
        }
    }

    pub fn pause(&self, id: &str, paused: bool) {
        self.file(id, |f| f.paused = paused);
    }

    pub fn seek(&self, id: &str, seconds: f64) {
        self.file(id, |f| (f.at, f.seek) = (seconds, Some(seconds)));
    }

    fn file(&self, id: &str, change: impl FnOnce(&mut File)) {
        let Some(r) = self.runs.get(id) else { return };
        let mut i = r.shared.lock();
        if let Some(f) = &mut i.file {
            change(f);
            i.pressed = true;
            r.shared.changed.notify_all();
        }
    }

    fn start(&mut self, ctx: &Context, stream: &Stream) {
        let shared = Arc::new(Shared {
            videos: self.videos.clone(),
            ctx: ctx.clone(),
            inner: Mutex::new(Inner {
                state: State::Connecting,
                picture: None,
                file: None,
                pressed: false,
                asked: Instant::now(),
                open: None,
                retry: false,
                stop: false,
                over: false,
            }),
            changed: Condvar::new(),
        });
        let (s, of) = (shared.clone(), stream.clone());
        let thread = std::thread::Builder::new().name("video-play".into()).spawn(move || {
            run(&s, &of);
            s.lock().over = true;
        });
        if let Err(e) = thread {
            let end = lost(e.to_string());
            shared.set(State::Ended { end, again: false });
        }
        let run = Run {
            stream: stream.clone(),
            shared,
            texture: None,
        };
        self.runs.insert(stream.id.clone(), run);
    }

    pub fn stop(&mut self, id: &str) {
        let Some(r) = self.runs.remove(id) else { return };
        let mut i = r.shared.lock();
        i.stop = true;
        let open = i.open.take();
        drop(i);
        r.shared.changed.notify_all();
        // Now, not when its thread gets to it: the next one may need the same port.
        if let Some(id) = open {
            self.videos.close(id);
        }
        if let (Some(t), Some(gpu)) = (r.texture, &self.gpu) {
            gpu.renderer.write().free_texture(&t.id);
        }
    }
}

impl Drop for Players {
    fn drop(&mut self) {
        for id in self.runs.keys().cloned().collect::<Vec<_>>() {
            self.stop(&id);
        }
    }
}

fn upload(gpu: &RenderState, to: &mut Option<Texture>, p: &Picture) {
    let [w, h] = p.size;
    let most = gpu.device.limits().max_texture_dimension_2d as usize;
    if w == 0 || h == 0 || w > most || h > most || p.bytes.len() != w * h * 4 {
        return;
    }
    let size = wgpu::Extent3d {
        width: w as u32,
        height: h as u32,
        depth_or_array_layers: 1,
    };
    let format = if p.bgra {
        wgpu::TextureFormat::Bgra8Unorm
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    if to.as_ref().is_none_or(|t| t.size != p.size || t.texture.format() != format) {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("video"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut renderer = gpu.renderer.write();
        if let Some(old) = to.take() {
            renderer.free_texture(&old.id);
        }
        let id = renderer.register_native_texture(&gpu.device, &view, wgpu::FilterMode::Linear);
        *to = Some(Texture { id, texture, size: p.size });
    }
    if let Some(t) = to {
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * 4),
            rows_per_image: None,
        };
        gpu.queue.write_texture(t.texture.as_image_copy(), &p.bytes, layout, size);
    }
}
