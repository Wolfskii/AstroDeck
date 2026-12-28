//! Building blocks shared by every view: CSS-like units, icons, images, shadows and animation.
use super::text::Txt;
use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, rgba, size,
    AnyElement, App, AssetSource, Bounds, BoxShadow, Corners, Div, Element, ElementId,
    GlobalElementId, Hsla, IntoElement, LayoutId, Pixels, RenderImage, SharedString, Style,
    TransformationMatrix, Window,
};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// SVG assets are addressed by their own source, so icons are plain constants in the code.
pub struct InlineSvgs;

impl AssetSource for InlineSvgs {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(path
            .starts_with("<svg")
            .then(|| Cow::Owned(path.as_bytes().to_vec())))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub const fn rem(value: f32) -> f32 {
    value * 16.0
}

/// The window size, for `vw`, `vh` and media queries.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub w: f32,
    pub h: f32,
}

impl View {
    pub fn of(window: &Window) -> Self {
        let size = window.viewport_size();
        // Windows reports nonsense for a window that is minimized or not shown yet.
        let sane = |side: gpui::Pixels| f32::from(side).clamp(1.0, 32768.0);
        Self {
            w: sane(size.width),
            h: sane(size.height),
        }
    }
    pub fn vw(self, value: f32) -> f32 {
        self.w * value / 100.0
    }
    pub fn vh(self, value: f32) -> f32 {
        self.h * value / 100.0
    }
    /// `clamp(low rem, mid vw, high rem)`
    pub fn fluid(self, low: f32, mid: f32, high: f32) -> f32 {
        self.vw(mid).max(rem(low)).min(rem(high))
    }
}

/// `0xRRGGBB` with an alpha from 0 to 1.
pub fn alpha(color: u32, alpha: f32) -> Hsla {
    let mut color = Hsla::from(rgb(color));
    color.a = alpha;
    color
}

pub fn white(opacity: f32) -> Hsla {
    alpha(0xffffff, opacity)
}

pub fn black(opacity: f32) -> Hsla {
    alpha(0x000000, opacity)
}

pub fn mix(from: u32, to: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |shift: u32| {
        let a = ((from >> shift) & 0xff) as f32;
        let b = ((to >> shift) & 0xff) as f32;
        ((a + (b - a) * amount).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

pub fn mix_hsla(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    let (a, b) = (gpui::Rgba::from(from), gpui::Rgba::from(to));
    // CSS interpolates premultiplied colors.
    let lerp = |x: f32, y: f32| x + (y - x) * amount;
    let alpha = lerp(a.a, b.a);
    let channel = |x: f32, y: f32| {
        if alpha <= 0.0 {
            0.0
        } else {
            lerp(x * a.a, y * b.a) / alpha
        }
    };
    gpui::Rgba {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: alpha,
    }
    .into()
}

/// A monochrome SVG in the current text color, so it follows hover styles of its parent.
pub struct Icon {
    svg: SharedString,
    w: f32,
    h: f32,
    color: Option<Hsla>,
    turn: f32,
    press: Option<f32>,
}

/// Whether the left mouse button is down; set by the root view.
pub static PRESSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn icon(svg: impl Into<SharedString>, size: f32) -> Icon {
    Icon {
        svg: svg.into(),
        w: size,
        h: size,
        color: None,
        turn: 0.0,
        press: None,
    }
}

impl Icon {
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
    /// Shrinks a little while the square button of this size around it is held down.
    pub fn pressable(mut self, button: f32) -> Self {
        self.press = Some(button);
        self
    }
    /// Rotation around the center, in turns.
    pub fn turned(mut self, turn: f32) -> Self {
        self.turn = turn;
        self
    }
}

impl IntoElement for Icon {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Icon {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style {
            flex_shrink: 0.0,
            ..Default::default()
        };
        style.size = size(px(self.w).into(), px(self.h).into());
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let color = self.color.unwrap_or_else(|| window.text_style().color);
        let mut matrix = TransformationMatrix::unit();
        let center = bounds.center().scale(window.scale_factor());
        let back = bounds.center().map(|at| -at).scale(window.scale_factor());
        let held = self.press.is_some_and(|button| {
            let half = point(px(button / 2.0), px(button / 2.0));
            PRESSED.load(std::sync::atomic::Ordering::Relaxed)
                && Bounds::from_corners(bounds.center() - half, bounds.center() + half)
                    .contains(&window.mouse_position())
        });
        if held {
            matrix = matrix
                .translate(center)
                .scale(size(0.94, 0.94))
                .translate(back);
        }
        if self.turn != 0.0 {
            matrix = matrix
                .translate(center)
                .rotate(gpui::radians(self.turn * std::f32::consts::TAU))
                .translate(back);
        }
        let _ = window.paint_svg(bounds, self.svg.clone(), matrix, color, cx);
    }
}

/// Resized copies of large images. The GPU samples without mipmaps, so a big cover drawn small
/// would shimmer; the browser filters it down.
pub fn fitted(image: &Arc<RenderImage>, width: f32, height: f32) -> Arc<RenderImage> {
    type Key = (usize, u32, u32);
    type Entry = (std::sync::Weak<RenderImage>, Arc<RenderImage>);
    static CACHE: OnceLock<Mutex<HashMap<Key, Entry>>> = OnceLock::new();
    let (width, height) = (width.ceil().max(1.0) as u32, height.ceil().max(1.0) as u32);
    let source = image.size(0);
    let (sw, sh) = (source.width.0 as u32, source.height.0 as u32);
    if sw == 0 || sh == 0 || (sw as f32 <= width as f32 * 1.2 && sh as f32 <= height as f32 * 1.2) {
        return image.clone();
    }
    let key = (Arc::as_ptr(image) as usize, width, height);
    let cache = CACHE.get_or_init(Default::default);
    let mut cache = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((owner, scaled)) = cache.get(&key) {
        if owner.strong_count() > 0 {
            return scaled.clone();
        }
    }
    cache.retain(|_, (owner, _)| owner.strong_count() > 0);
    let Some(source) = image
        .as_bytes(0)
        .and_then(|bytes| image::RgbaImage::from_raw(sw, sh, bytes.to_vec()))
    else {
        return image.clone();
    };
    // Cover: scale so both sides fill the box, and crop the overflow evenly.
    let scale = (width as f32 / sw as f32).max(height as f32 / sh as f32);
    let (cw, ch) = (
        ((width as f32 / scale).round() as u32).clamp(1, sw),
        ((height as f32 / scale).round() as u32).clamp(1, sh),
    );
    let cropped =
        image::imageops::crop_imm(&source, (sw - cw) / 2, (sh - ch) / 2, cw, ch).to_image();
    let scaled = image::imageops::resize(
        &cropped,
        width,
        height,
        image::imageops::FilterType::Triangle,
    );
    let scaled = Arc::new(RenderImage::new(vec![image::Frame::new(scaled)]));
    cache.insert(key, (Arc::downgrade(image), scaled.clone()));
    scaled
}

/// An image that fills its box like `object-fit: cover`.
pub fn cover(image: &Arc<RenderImage>, radius: f32) -> Div {
    picture(image, radius, false)
}

/// An image that is shown whole, like `object-fit: contain`.
pub fn contain(image: &Arc<RenderImage>, radius: f32) -> Div {
    picture(image, radius, true)
}

fn picture(image: &Arc<RenderImage>, radius: f32, whole: bool) -> Div {
    let image = image.clone();
    div().relative().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let factor = window.scale_factor();
                let mut bounds = bounds;
                if whole {
                    let source = image.size(0);
                    let (sw, sh) = (source.width.0 as f32, source.height.0 as f32);
                    let scale =
                        (f32::from(bounds.size.width) / sw).min(f32::from(bounds.size.height) / sh);
                    let area = size(px(sw * scale), px(sh * scale));
                    let half = point(area.width / 2.0, area.height / 2.0);
                    bounds = Bounds::new(bounds.center() - half, area);
                }
                let scaled = fitted(
                    &image,
                    f32::from(bounds.size.width) * factor,
                    f32::from(bounds.size.height) * factor,
                );
                let source = scaled.size(0);
                let (sw, sh) = (source.width.0 as f32, source.height.0 as f32);
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let scale = (w / sw).max(h / sh);
                let fitted = size(px(sw * scale), px(sh * scale));
                let origin = bounds.center() - point(fitted.width / 2.0, fitted.height / 2.0);
                let mask = gpui::ContentMask { bounds };
                window.with_content_mask(Some(mask), |window| {
                    let _ = window.paint_image(
                        Bounds::new(origin, fitted),
                        Corners::all(px(radius)),
                        scaled,
                        0,
                        false,
                    );
                });
            },
        )
        .absolute()
        .inset_0(),
    )
}

pub fn shadow(y: f32, blur: f32, color: Hsla) -> BoxShadow {
    spread(y, blur, 0.0, color)
}

pub fn spread(y: f32, blur: f32, spread: f32, color: Hsla) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
    }
}

/// The part of a black shadow outside a rounded box, `reach` around it, in device pixels.
fn shadow_picture(
    w: usize,
    h: usize,
    radius: f32,
    y: f32,
    blur: f32,
    opacity: f32,
    reach: usize,
) -> Option<RenderImage> {
    let (full_w, full_h) = (w + reach * 2, h + reach * 2);
    // How much of a pixel a rounded box covers, with (0, 0) at its top left corner.
    let cover = |x: f32, y: f32| {
        let dx = (radius - x).max(x - (w as f32 - radius));
        let dy = (radius - y).max(y - (h as f32 - radius));
        let away = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
        (0.5 - away).clamp(0.0, 1.0)
    };
    let sigma = (blur / 2.0).max(0.01);
    let far = (sigma * 3.0).ceil() as usize;
    let weight = |at: usize| (-((at as f32 / sigma).powi(2)) / 2.0).exp();
    let total = weight(0) + 2.0 * (1..=far).map(weight).sum::<f32>();
    let kernel: Vec<f32> = (0..=far).map(|at| weight(at) / total).collect();
    // The box is symmetric, so a quarter of it is enough.
    let (half_w, half_h) = (full_w.div_ceil(2), full_h.div_ceil(2));
    let blurred = |line: &[f32], at: usize, full: usize| -> f32 {
        let sample = |at: isize| {
            if at < 0 || at >= full as isize {
                return 0.0;
            }
            let at = at as usize;
            line[at.min(full - 1 - at)]
        };
        let around = |by: usize| sample(at as isize - by as isize) + sample((at + by) as isize);
        line[at] * kernel[0] + (1..=far).map(|by| around(by) * kernel[by]).sum::<f32>()
    };
    let inside = |at: usize| at as f32 + 0.5 - reach as f32;
    // Away from the corners and edges everything is the same, so only that part is calculated.
    let varied = reach + radius.ceil() as usize + far + 2;
    let (some_w, some_h) = (half_w.min(varied), half_h.min(varied));
    let mut columns = vec![vec![0.0; half_h]; some_w];
    for row in 0..some_h {
        let line: Vec<f32> = (0..half_w).map(|x| cover(inside(x), inside(row))).collect();
        for (x, column) in columns.iter_mut().enumerate() {
            column[row] = blurred(&line, x, full_w);
        }
    }
    for column in &mut columns {
        let same = column[some_h - 1];
        column[some_h..].fill(same);
        *column = (0..some_h)
            .map(|row| blurred(column, row, full_h))
            .collect();
    }
    let mut pixels = image::RgbaImage::new(full_w as u32, full_h as u32);
    for (x, row, pixel) in pixels.enumerate_pixels_mut() {
        let (x, row) = (x as usize, row as usize);
        let from = row as isize - y.round() as isize;
        if from < 0 || from >= full_h as isize {
            continue;
        }
        let from = from as usize;
        let shade = columns[x.min(full_w - 1 - x).min(some_w - 1)]
            [from.min(full_h - 1 - from).min(some_h - 1)];
        let shown = shade * opacity * (1.0 - cover(inside(x), inside(row)));
        pixel.0[3] = (shown * 255.0).round() as u8;
    }
    Some(RenderImage::new(vec![image::Frame::new(pixels)]))
}

/// CSS keeps a box shadow out from under the box itself, which shows with translucent boxes.
/// gpui paints it under the whole box, so this one is a picture with the box cut out.
pub fn outer_shadow(radius: f32, y: f32, blur: f32, opacity: f32) -> AnyElement {
    type Key = (usize, usize, [u32; 5]);
    /// The pictures used last, newest at the end.
    static MADE: Mutex<Vec<(Key, Arc<RenderImage>)>> = Mutex::new(Vec::new());
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let factor = window.scale_factor();
            let area = bounds.map(|part| (f32::from(part) * factor).round() as usize);
            let key = (
                area.size.width,
                area.size.height,
                [factor, radius, y, blur, opacity].map(f32::to_bits),
            );
            let reach = ((blur * 1.5 + y) * factor).ceil() as usize;
            let Ok(mut made) = MADE.lock() else { return };
            if let Some(index) = made.iter().position(|(known, _)| *known == key) {
                let known = made.remove(index);
                made.push(known);
            } else {
                let picture = shadow_picture(
                    key.0,
                    key.1,
                    radius * factor,
                    y * factor,
                    blur * factor,
                    opacity,
                    reach,
                );
                let Some(picture) = picture else { return };
                made.push((key, Arc::new(picture)));
                if made.len() > 12 {
                    let _ = window.drop_image(made.remove(0).1);
                }
            }
            let Some((_, picture)) = made.last().cloned() else {
                return;
            };
            let place = |at: usize, by: usize| px((at as f32 - by as f32) / factor);
            let whole = Bounds::new(
                point(place(area.origin.x, reach), place(area.origin.y, reach)),
                size(
                    place(area.size.width + reach * 2, 0),
                    place(area.size.height + reach * 2, 0),
                ),
            );
            let _ = window.paint_image(whole, Corners::default(), picture, 0, false);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// A gradient with any number of stops, built from two-stop pieces. `horizontal` runs left to
/// right, otherwise top to bottom.
pub fn gradient(horizontal: bool, stops: &[(f32, Hsla)]) -> Div {
    let mut layer = div().absolute().inset_0();
    for pair in stops.windows(2) {
        let ((from, a), (to, b)) = (pair[0], pair[1]);
        let piece = div().absolute().bg(linear_gradient(
            if horizontal { 90. } else { 180. },
            linear_color_stop(a, 0.),
            linear_color_stop(b, 1.),
        ));
        let (start, length) = (gpui::relative(from), gpui::relative(to - from));
        layer = layer.child(if horizontal {
            piece.top_0().bottom_0().left(start).w(length)
        } else {
            piece.left_0().right_0().top(start).h(length)
        });
    }
    layer
}

/// `radial-gradient(<rx> <ry> at <cx> <cy>, color, transparent <end>)`, drawn as an image.
/// All lengths are fractions of the box, except `radius` which is in pixels.
pub fn radial(
    key: &'static str,
    color: u32,
    opacity: f32,
    geometry: impl Fn(f32, f32) -> (f32, f32, f32, f32) + 'static,
) -> AnyElement {
    type Cache = Mutex<HashMap<(&'static str, u32, u32, u32), Arc<RenderImage>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            // A soft glow has no detail, so a quarter of the resolution is enough.
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let (iw, ih) = (
                (w / 4.0).ceil().max(1.0) as u32,
                (h / 4.0).ceil().max(1.0) as u32,
            );
            let cache = CACHE.get_or_init(Default::default);
            let mut cache = cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let image = cache.entry((key, color, iw, ih)).or_insert_with(|| {
                let (cx, cy, rx, ry) = geometry(w, h);
                let buffer = image::RgbaImage::from_fn(iw, ih, |x, y| {
                    let dx = (x as f32 * 4.0 + 2.0 - cx) / rx;
                    let dy = (y as f32 * 4.0 + 2.0 - cy) / ry;
                    let fade = 1.0 - (dx * dx + dy * dy).sqrt().min(1.0);
                    let a = (fade * opacity * 255.0).round() as u8;
                    image::Rgba([color as u8, (color >> 8) as u8, (color >> 16) as u8, a])
                });
                Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
            });
            let _ = window.paint_image(bounds, Corners::default(), image.clone(), 0, false);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// A value that eases toward its target, like a CSS transition.
#[derive(Clone, Copy)]
pub struct Transition {
    from: f32,
    to: f32,
    started: Instant,
    duration: Duration,
    curve: [f32; 4],
}

impl Transition {
    pub fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            started: Instant::now(),
            duration: Duration::ZERO,
            curve: [0.25, 0.1, 0.25, 1.0],
        }
    }
    /// A `cubic-bezier` other than `ease`.
    pub fn curve(mut self, curve: [f32; 4]) -> Self {
        self.curve = curve;
        self
    }
    pub fn target(&self) -> f32 {
        self.to
    }
    pub fn set(&mut self, to: f32, duration: Duration) {
        if self.to != to {
            *self = Self {
                from: self.value(),
                to,
                started: Instant::now(),
                duration,
                curve: self.curve,
            };
        }
    }
    pub fn active(&self) -> bool {
        self.started.elapsed() < self.duration
    }
    /// The eased value.
    pub fn value(&self) -> f32 {
        if self.duration.is_zero() {
            return self.to;
        }
        let t = (self.started.elapsed().as_secs_f32() / self.duration.as_secs_f32()).min(1.0);
        self.from
            + (self.to - self.from)
                * bezier(
                    t,
                    self.curve[0],
                    self.curve[1],
                    self.curve[2],
                    self.curve[3],
                )
    }
}

/// A color that eases to its new value.
#[derive(Clone, Copy)]
pub struct ColorFade {
    from: u32,
    to: u32,
    step: Transition,
}

impl ColorFade {
    pub fn new(color: u32) -> Self {
        Self {
            from: color,
            to: color,
            step: Transition::new(1.0),
        }
    }
    pub fn set(&mut self, color: u32, duration: Duration) {
        if self.to != color {
            let mut step = Transition::new(0.0);
            step.set(1.0, duration);
            *self = Self {
                from: self.value(),
                to: color,
                step,
            };
        }
    }
    pub fn active(&self) -> bool {
        self.step.active()
    }
    pub fn value(&self) -> u32 {
        mix(self.from, self.to, self.step.value())
    }
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at time `t`.
pub fn bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let curve = |a: f32, b: f32, s: f32| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * a + 3.0 * inv * s * s * b + s * s * s
    };
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..18 {
        let mid = (low + high) / 2.0;
        if curve(x1, x2, mid) < t {
            low = mid
        } else {
            high = mid
        }
    }
    curve(y1, y2, (low + high) / 2.0)
}

/// A `<button>` label: Chromium draws form controls in Arial unless told otherwise.
pub fn label(text: impl Into<SharedString>) -> Txt {
    super::text::txt(text).family("Arial")
}

pub fn hex(value: &str, fallback: u32) -> u32 {
    crate::parse_color(value, fallback)
}

pub fn clear() -> Hsla {
    rgba(0).into()
}

/// `minutes:seconds`
pub fn clock_time(ms: u64) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
