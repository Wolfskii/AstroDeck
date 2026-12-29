//! Animated backgrounds. A thread with its own offscreen OpenGL context runs the shaders of the
//! Svelte app and hands finished frames to the interface.
mod gl;
mod paper;
mod three;

use gpui::RenderImage;
use std::sync::{
    mpsc::{self, RecvTimeoutError},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

pub const DEFAULT_COLORS: [u32; 4] = [0x3d4a7a, 0x1a2a44, 0x5a3d6e, 0x12141c];
/// The backgrounds move slowly, and every frame is copied to the interface.
const FRAME: Duration = Duration::from_millis(33);
/// Larger windows get an enlarged picture.
const MAX_PIXELS: f32 = 2560.0 * 1440.0;

/// What to draw.
#[derive(Clone, PartialEq)]
pub struct Look {
    pub style: String,
    pub palette: Vec<u32>,
    pub cover: Option<Cover>,
    pub fade: Duration,
    /// Size in layout pixels, and how many device pixels one of them has.
    pub size: (f32, f32),
    pub scale: f32,
    /// Shows the picture this long after the start instead of moving, for comparisons.
    pub frozen: Option<Duration>,
}

#[derive(Clone)]
pub struct Cover(pub Arc<RenderImage>);

impl PartialEq for Cover {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

enum Message {
    Look(Option<Look>),
    Bands(Option<Vec<f32>>),
}

/// A picture and the style it shows.
type Frame = (String, Arc<RenderImage>);

pub struct Scene {
    messages: mpsc::Sender<Message>,
    frame: Arc<Mutex<Option<Frame>>>,
}

impl Scene {
    /// Starts the thread; `ready` runs on it after each new frame.
    pub fn start(ready: impl Fn() + Send + 'static) -> Self {
        let (messages, inbox) = mpsc::channel();
        let frame = Arc::new(Mutex::new(None));
        let slot = frame.clone();
        std::thread::Builder::new()
            .name("scene".into())
            .spawn(move || {
                if let Err(error) = run(&inbox, &slot, &ready) {
                    eprintln!("Animated background unavailable: {error}");
                }
            })
            .expect("start the scene thread");
        Self { messages, frame }
    }

    /// `None` stops drawing; the next look starts from the beginning.
    pub fn show(&self, look: Option<Look>) {
        let _ = self.messages.send(Message::Look(look));
    }

    pub fn hear(&self, bands: Option<Vec<f32>>) {
        let _ = self.messages.send(Message::Bands(bands));
    }

    pub fn take_frame(&self) -> Option<Frame> {
        self.frame.lock().ok()?.take()
    }
}

/// One background style with its state.
trait Style {
    fn set_palette(&mut self, palette: &[u32], fade: Duration);
    fn set_cover(&mut self, gl: &glow::Context, cover: Option<&Cover>);
    /// `real` is the time since the last frame, `step` the same but never more than 50 ms.
    fn draw(
        &mut self,
        gl: &glow::Context,
        view: Viewport,
        real: f32,
        step: f32,
        bands: Option<&[f32]>,
    );
    fn transparent(&self) -> bool {
        false
    }
    /// The most device pixels per layout pixel it is drawn with.
    fn max_scale(&self) -> f32 {
        f32::INFINITY
    }
    fn dispose(&mut self, gl: &glow::Context);
}

#[derive(Clone, Copy)]
struct Viewport {
    width: i32,
    height: i32,
    scale: f32,
}

fn viewport(look: &Look, max_scale: f32) -> Viewport {
    let mut scale = look.scale.min(max_scale);
    let pixels = look.size.0 * look.size.1 * scale * scale;
    scale *= (MAX_PIXELS / pixels.max(1.0)).sqrt().min(1.0);
    Viewport {
        width: ((look.size.0 * scale).round() as i32).max(1),
        height: ((look.size.1 * scale).round() as i32).max(1),
        scale,
    }
}

fn run(
    inbox: &mpsc::Receiver<Message>,
    slot: &Mutex<Option<Frame>>,
    ready: &dyn Fn(),
) -> Result<(), String> {
    let mut canvas: Option<gl::Canvas> = None;
    let mut look: Option<Look> = None;
    let mut style: Option<Box<dyn Style>> = None;
    let mut bands = None;
    let mut last = Instant::now();
    let mut done = false;
    loop {
        let wait = if look.is_none() || done {
            Duration::from_secs(3600)
        } else {
            (last + FRAME).saturating_duration_since(Instant::now())
        };
        let mut message = inbox.recv_timeout(wait);
        loop {
            match message {
                Ok(Message::Bands(next)) => bands = next,
                Ok(Message::Look(next)) => {
                    done = false;
                    if look.as_ref().map(|look| &look.style)
                        != next.as_ref().map(|look| &look.style)
                    {
                        if let (Some(mut old), Some(canvas)) = (style.take(), &canvas) {
                            old.dispose(&canvas.gl);
                        }
                    } else if let (Some(style), Some(old), Some(next), Some(canvas)) =
                        (&mut style, &look, &next, &canvas)
                    {
                        if old.cover != next.cover {
                            style.set_cover(&canvas.gl, next.cover.as_ref());
                        }
                        if old.palette != next.palette {
                            style.set_palette(&next.palette, next.fade);
                        }
                    }
                    look = next;
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            message = inbox.recv_timeout(Duration::ZERO);
        }
        let Some(look) = &look else { continue };
        if done || last.elapsed() < FRAME && style.is_some() {
            continue;
        }
        let first = canvas.is_none();
        let canvas = match &mut canvas {
            Some(canvas) => canvas,
            empty => empty.insert(gl::Canvas::new()?),
        };
        let mut real = last.elapsed().as_secs_f32();
        last = Instant::now();
        let style = match &mut style {
            Some(style) => style,
            empty => {
                real = 0.0;
                // The app starts with the default colors and fades to the ones of the screen.
                let start = Look {
                    palette: if first {
                        DEFAULT_COLORS.to_vec()
                    } else {
                        look.palette.clone()
                    },
                    ..look.clone()
                };
                let mut style = if three::STYLES.contains(&look.style.as_str()) {
                    three::create(&canvas.gl, &start)?
                } else {
                    paper::create(&canvas.gl, &start)?
                };
                if first {
                    style.set_palette(&look.palette, look.fade);
                }
                empty.insert(style)
            }
        };
        let view = viewport(look, style.max_scale());
        canvas.resize(view.width, view.height)?;
        if let Some(at) = look.frozen {
            for _ in 0..(at.as_millis() / 50).max(1) {
                style.draw(&canvas.gl, view, 0.05, 0.05, bands.as_deref());
            }
            done = true;
        } else {
            style.draw(&canvas.gl, view, real, real.min(0.05), bands.as_deref());
        }
        let picture = canvas.read(!style.transparent())?;
        if let Ok(mut slot) = slot.lock() {
            *slot = Some((look.style.clone(), Arc::new(picture)));
        }
        ready();
    }
}

/// `t` of 0 to 1 slowed down at both ends.
fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

/// Random numbers from 0 to 1. Comparisons with the Svelte app use the same number everywhere.
struct Random {
    state: u64,
    fixed: Option<f32>,
}

impl Random {
    fn new(fixed: Option<f32>) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |time| time.as_nanos() as u64);
        Self {
            state: seed | 1,
            fixed,
        }
    }

    fn next(&mut self) -> f32 {
        if let Some(fixed) = self.fixed {
            return fixed;
        }
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        (self.state >> 40) as f32 / (1u32 << 24) as f32
    }
}

/// The moment comparisons show: 160 steps of 50 ms.
pub const FROZEN: Duration = Duration::from_millis(8000);

/// What `Math.random` returns while screenshots are taken.
pub const FIXED_RANDOM: f32 = 210.0 / 360.0;
