//! The styles that are one fragment shader over the whole picture. The values the shaders get
//! follow `src/lib/shaderBackground.ts`.
use super::{ease_in_out, gl, Cover, Look, Style, Viewport, DEFAULT_COLORS};
use glow::HasContext;
use std::{collections::BTreeMap, time::Duration};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f32),
    Vector(Vec<f32>),
    /// Colors with alpha, for `uniform vec4 name[]`.
    Colors(Vec<[f32; 4]>),
}

pub type Uniforms = BTreeMap<&'static str, Value>;

type Rgb = [f32; 3];

fn rgb(color: u32) -> Rgb {
    [16, 8, 0].map(|shift| (color >> shift & 255) as f32 / 255.0)
}

fn rgba(color: u32) -> [f32; 4] {
    let [r, g, b] = rgb(color);
    [r, g, b, 1.0]
}

fn hex(color: Rgb) -> u32 {
    color
        .iter()
        .fold(0, |hex, part| hex << 8 | (part * 255.0).round() as u32)
}

fn luma([r, g, b]: Rgb) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

fn chroma(color: Rgb) -> f32 {
    color.iter().fold(0.0_f32, |a, &b| a.max(b)) - color.iter().fold(1.0_f32, |a, &b| a.min(b))
}

fn lift(color: Rgb, target: f32) -> Rgb {
    let luma = luma(color);
    if luma >= target {
        return color;
    }
    color.map(|part| (part * target / luma.max(0.04)).min(1.0))
}

fn vivid(color: u32, target: f32, min_chroma: f32) -> Rgb {
    let mut color = lift(rgb(color), target);
    let chroma = chroma(color);
    if chroma < min_chroma && color.iter().any(|&part| part > 0.04) {
        let mid = color.iter().sum::<f32>() / 3.0;
        let scale = min_chroma / chroma.max(0.05);
        color = color.map(|part| (mid + (part - mid) * scale).clamp(0.0, 1.0));
    }
    lift(rgb(hex(color)), target)
}

fn hsv(color: u32) -> (f32, f32, f32) {
    let [r, g, b] = rgb(color);
    let max = r.max(g).max(b);
    let delta = chroma([r, g, b]);
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    (hue, if max == 0.0 { 0.0 } else { delta / max }, max)
}

fn from_hsv(h: f32, s: f32, v: f32) -> u32 {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let color = match (h / 60.0) as u32 {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    hex(color.map(|part| part + v - c))
}

fn hue_distance(a: f32, b: f32) -> f32 {
    let distance = (a - b).abs() % 360.0;
    distance.min(360.0 - distance)
}

/// The two aurora colors and a number that is always the same for a palette.
fn aurora_pair(colors: &[u32]) -> (u32, u32, f32) {
    let mut hash = 2_166_136_261_u32;
    for color in colors {
        for letter in format!("#{color:06x}").bytes() {
            hash = (hash ^ u32::from(letter)).wrapping_mul(16_777_619);
        }
    }
    let random = hash as f32 / 4_294_967_296.0;
    let hue = |color| hsv(color).0;
    let mut ranked = colors.to_vec();
    ranked.sort_by(|a, b| chroma(rgb(*b)).total_cmp(&chroma(rgb(*a))));
    let start = ((random * ranked.len().min(3) as f32) as usize).min(ranked.len() - 1);
    let mut base = ranked[start];
    let mut high = ranked[0];
    let mut best = -1.0;
    for &color in ranked.iter().filter(|&&color| color != base) {
        let score = hue_distance(hue(color), hue(base)) / 180.0 * 1.7
            + chroma(rgb(color)) * 0.85
            + (luma(rgb(color)) - luma(rgb(base))).abs() * 0.9;
        if score > best {
            (best, high) = (score, color);
        }
    }
    if hue_distance(hue(base), hue(high)) < 42.0 {
        let (h, s, v) = hsv(high);
        high = from_hsv(
            (h + 72.0 + random * 108.0 + 360.0) % 360.0,
            s.max(0.48),
            v.max(0.52),
        );
    }
    if luma(rgb(base)) > luma(rgb(high)) {
        std::mem::swap(&mut base, &mut high);
    }
    (base, high, random)
}

/// The values for a style, and how fast its time runs.
pub fn uniforms(style: &str, palette: &[u32]) -> (Uniforms, f32) {
    let colors = if palette.is_empty() {
        &DEFAULT_COLORS[..]
    } else {
        palette
    };
    let last = colors[colors.len() - 1];
    let color = |index: usize| colors.get(index).copied();
    let mut all = Uniforms::new();
    macro_rules! numbers {
        ($($name:ident: $value:expr),* $(,)?) => { $(all.insert(stringify!($name), Value::Number($value as f32));)* };
    }
    macro_rules! vectors {
        ($($name:ident: $value:expr),* $(,)?) => { $(all.insert(stringify!($name), Value::Vector($value.to_vec()));)* };
    }
    let list =
        |most: usize| Value::Colors(colors.iter().take(most).map(|&color| rgba(color)).collect());
    numbers! {
        u_fit: if style == "pulsing-border" { 1 } else { 2 },
        u_scale: 1, u_rotation: 0, u_originX: 0.5, u_originY: 0.5, u_offsetX: 0, u_offsetY: 0,
        u_worldWidth: 0, u_worldHeight: 0,
    }
    let (back, front) = (rgba(last), rgba(colors[0]));
    let speed = match style {
        "mesh-gradient" => {
            all.insert("u_colors", list(usize::MAX));
            numbers! { u_colorsCount: colors.len(), u_distortion: 0.72, u_swirl: 0.22, u_grainMixer: 0.08, u_grainOverlay: 0.06 }
            0.22
        }
        "dithering" => {
            vectors! { u_colorBack: back, u_colorFront: front }
            numbers! { u_shape: 2, u_type: 3, u_pxSize: 2.4, u_scale: 0.85 }
            0.35
        }
        "neuro-noise" => {
            vectors! { u_colorFront: front, u_colorMid: rgba(color(1).unwrap_or(colors[0])), u_colorBack: back }
            numbers! { u_brightness: 0.12, u_contrast: 0.28, u_scale: 1.1 }
            0.28
        }
        "grain-gradient" => {
            all.insert("u_colors", list(7));
            vectors! { u_colorBack: back }
            numbers! { u_colorsCount: colors.len().min(7), u_softness: 0.7, u_intensity: 0.45, u_noise: 0.35, u_shape: 6 }
            0.25
        }
        "metaballs" => {
            all.insert("u_colors", list(8));
            vectors! { u_colorBack: back }
            numbers! { u_colorsCount: colors.len().min(8), u_count: 12, u_size: 0.72 }
            0.32
        }
        "pulsing-border" => {
            all.insert("u_colors", list(5));
            vectors! { u_colorBack: [0.0; 4] }
            numbers! {
                u_colorsCount: colors.len().min(5), u_roundness: 0.03, u_thickness: 0.1, u_softness: 0.42,
                u_intensity: 0.52, u_bloom: 0.5, u_spots: 4, u_spotSize: 0.5, u_pulse: 0.7, u_smoke: 0.22,
                u_smokeSize: 0.45, u_aspectRatio: 1, u_marginLeft: 0.02, u_marginRight: 0.02,
                u_marginTop: 0.02, u_marginBottom: 0.02,
            }
            0.7
        }
        "fluted-glass" => {
            vectors! { u_colorBack: back, u_colorShadow: [0.0, 0.0, 0.0, 1.0], u_colorHighlight: front }
            numbers! {
                u_shadows: 0.28, u_highlights: 0.16, u_size: 0.55, u_shape: 3, u_distortionShape: 3,
                u_distortion: 0.55, u_angle: 12, u_shift: 0, u_stretch: 0.35, u_blur: 0.12, u_edges: 0.35,
                u_marginLeft: 0, u_marginRight: 0, u_marginTop: 0, u_marginBottom: 0,
                u_grainMixer: 0.06, u_grainOverlay: 0.05,
            }
            0.0
        }
        "water" => {
            vectors! { u_colorBack: back, u_colorHighlight: front }
            numbers! { u_highlights: 0.35, u_layering: 0.65, u_edges: 0.45, u_caustic: 0.55, u_waves: 0.4, u_size: 1.15 }
            0.35
        }
        "liquid-gradient" => {
            vectors! {
                u_color1: rgb(colors[0]),
                u_color2: rgb(last),
                u_color3: rgb(color(2).unwrap_or(colors[0])),
                u_color4: rgb(colors[colors.len().saturating_sub(2)]),
                u_color5: rgb(color(1).unwrap_or(colors[0])),
                u_color6: rgb(last),
                u_colorBack: rgb(last),
            }
            numbers! {
                u_speed: 1.5, u_intensity: 1.8, u_grainIntensity: 0.08, u_gradientSize: 0.45,
                u_gradientCount: 12, u_color1Weight: 0.5, u_color2Weight: 1.8,
            }
            0.45
        }
        "aurora" => {
            let (base, high, random) = aurora_pair(colors);
            let sky = |night: Rgb, amount: f32| {
                let back = rgb(last);
                [0, 1, 2].map(|i| night[i] * 0.82 + back[i] * amount * 0.18)
            };
            vectors! {
                u_colorBase: vivid(base, 0.4 + random * 0.1, 0.52),
                u_colorHigh: vivid(high, 0.72 + random * 0.14, 0.58),
                u_skyDark: sky([0.012, 0.047, 0.11], 0.35),
                u_skyDeep: sky([0.027, 0.059, 0.114], 0.45),
                u_starColor: vivid(high, 0.82, 0.4),
            }
            numbers! {
                u_dithering: 0.01, u_speed: 0.48 + random * 0.42, u_seed: 2.0 + random * 94.0,
                u_starDensity: 0.073, u_starSize: 0.92, u_starBlinkRate: 6.26, u_starIntensity: 0.52,
            }
            1.0
        }
        _ => {
            vectors! {
                u_colorA: lift(rgb(colors[0]), 0.48),
                u_colorB: lift(rgb(color(1).unwrap_or(colors[0])), 0.44),
                u_colorC: lift(rgb(color(2).unwrap_or(colors[0])), 0.5),
                u_colorBack: rgb(last),
            }
            numbers! { u_speed: 0.85 }
            match style {
                "vortex" => 0.48,
                "silk" => 0.62,
                "mosaic" => 0.55,
                _ => 0.72,
            }
        }
    };
    (all, speed)
}

/// The values that follow the cover colors; the others stay as they were at the start.
fn palette_uniforms(style: &str, palette: &[u32]) -> Uniforms {
    let mut all = uniforms(style, palette).0;
    all.retain(|name, _| name.starts_with("u_color") || name.starts_with("u_sky"));
    all
}

fn between(from: &Uniforms, to: &Uniforms, t: f32) -> Uniforms {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    to.iter()
        .map(|(&name, to)| {
            let value = match (from.get(name), to) {
                (Some(Value::Number(a)), Value::Number(b)) => Value::Number(mix(*a, *b)),
                (Some(Value::Vector(a)), Value::Vector(b)) => {
                    Value::Vector(a.iter().zip(b).map(|(a, b)| mix(*a, *b)).collect())
                }
                (Some(Value::Colors(a)), Value::Colors(b)) => Value::Colors(
                    (0..a.len().max(b.len()))
                        .map(|i| {
                            let (a, b) = (a[i.min(a.len() - 1)], b[i.min(b.len() - 1)]);
                            [0, 1, 2, 3].map(|part| mix(a[part], b[part]))
                        })
                        .collect(),
                ),
                _ => to.clone(),
            };
            (name, value)
        })
        .collect()
}

fn mix_palette(from: &[u32], to: &[u32], t: f32) -> Vec<u32> {
    (0..from.len().max(to.len()))
        .map(|i| {
            let (a, b) = (
                rgb(from[i.min(from.len() - 1)]),
                rgb(to[i.min(to.len() - 1)]),
            );
            hex([0, 1, 2].map(|part| a[part] + (b[part] - a[part]) * t))
        })
        .collect()
}

fn fragment(style: &str) -> Option<&'static str> {
    macro_rules! shaders {
        ($($name:literal),*) => { match style { $($name => Some(include_str!(concat!("shaders/", $name, ".frag"))),)* _ => None } };
    }
    shaders!(
        "mesh-gradient",
        "dithering",
        "neuro-noise",
        "grain-gradient",
        "metaballs",
        "pulsing-border",
        "fluted-glass",
        "water",
        "liquid-gradient",
        "aurora",
        "plasma",
        "kaleido",
        "silk",
        "vortex",
        "mosaic"
    )
}

struct Paper {
    style: String,
    program: glow::Program,
    corners: glow::Buffer,
    noise: glow::Texture,
    cover: Option<glow::Texture>,
    cover_ratio: f32,
    values: Uniforms,
    speed: f32,
    /// Seconds of shader time.
    time: f64,
    from: Vec<u32>,
    to: Vec<u32>,
    shown: Vec<u32>,
    /// Seconds since the colors started to change, and how long that takes.
    fade: Option<(f32, f32)>,
}

fn texture(
    gl: &glow::Context,
    width: i32,
    height: i32,
    format: u32,
    bytes: &[u8],
) -> Result<glow::Texture, String> {
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        for (name, value) in [
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            width,
            height,
            0,
            format,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(bytes)),
        );
        Ok(texture)
    }
}

pub fn create(gl: &glow::Context, look: &Look) -> Result<Box<dyn Style>, String> {
    let shader =
        fragment(&look.style).ok_or_else(|| format!("unknown background {}", look.style))?;
    let program = gl::program(gl, include_str!("shaders/paper.vert"), shader)?;
    let corners = unsafe {
        let buffer = gl.create_buffer()?;
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
        let corners = [-1.0_f32, -1., 1., -1., -1., 1., -1., 1., 1., -1., 1., 1.];
        let bytes: Vec<u8> = corners
            .iter()
            .flat_map(|corner| corner.to_ne_bytes())
            .collect();
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
        buffer
    };
    let noise = image::load_from_memory(include_bytes!("shaders/noise.png"))
        .map_err(|error| error.to_string())?
        .into_rgba8();
    let noise = texture(
        gl,
        noise.width() as i32,
        noise.height() as i32,
        glow::RGBA,
        &noise,
    )?;
    let (values, speed) = uniforms(&look.style, &look.palette);
    let mut paper = Paper {
        style: look.style.clone(),
        program,
        corners,
        noise,
        cover: None,
        cover_ratio: 1.0,
        values,
        speed,
        time: 0.0,
        from: look.palette.clone(),
        to: look.palette.clone(),
        shown: look.palette.clone(),
        fade: None,
    };
    paper.set_cover(gl, look.cover.as_ref());
    Ok(Box::new(paper))
}

impl Style for Paper {
    fn set_palette(&mut self, palette: &[u32], fade: Duration) {
        if self.to == palette && self.shown == palette {
            return;
        }
        self.from = self.shown.clone();
        self.to = palette.to_vec();
        self.fade = Some((0.0, fade.as_secs_f32().max(0.2)));
    }

    fn set_cover(&mut self, gl: &glow::Context, cover: Option<&Cover>) {
        if !matches!(self.style.as_str(), "fluted-glass" | "water") {
            return;
        }
        if let Some(old) = self.cover.take() {
            unsafe { gl.delete_texture(old) };
        }
        let picture = cover.and_then(|cover| {
            let size = cover.0.size(0);
            Some((size.width.0, size.height.0, cover.0.as_bytes(0)?))
        });
        let (width, height, bytes) = picture.unwrap_or((1, 1, &[0; 4]));
        self.cover_ratio = width as f32 / height as f32;
        self.cover = texture(gl, width, height, glow::BGRA, bytes).ok();
    }

    fn draw(
        &mut self,
        gl: &glow::Context,
        view: Viewport,
        real: f32,
        step: f32,
        _: Option<&[f32]>,
    ) {
        if let Some((at, length)) = &mut self.fade {
            *at += real;
            let t = (*at / *length).min(1.0);
            let eased = ease_in_out(t);
            let mixed = between(
                &palette_uniforms(&self.style, &self.from),
                &palette_uniforms(&self.style, &self.to),
                eased,
            );
            self.values.extend(mixed);
            self.shown = mix_palette(&self.from, &self.to, eased);
            if t >= 1.0 {
                self.fade = None;
            }
        }
        // Fluted glass has speed 0, so its glass stands still like in the Svelte app.
        self.time += f64::from(step * self.speed);
        let seconds = self.time as f32;
        if self.style == "fluted-glass" {
            self.values
                .insert("u_shift", Value::Number((seconds * 0.45).sin() * 0.22));
            self.values.insert(
                "u_angle",
                Value::Number(10.0 + (seconds * 0.18).sin() * 14.0),
            );
        }
        unsafe {
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.use_program(Some(self.program));
            let place = |name: &str| gl.get_uniform_location(self.program, name);
            gl.uniform_1_f32(place("u_time").as_ref(), seconds);
            gl.uniform_2_f32(
                place("u_resolution").as_ref(),
                view.width as f32,
                view.height as f32,
            );
            gl.uniform_1_f32(place("u_pixelRatio").as_ref(), view.scale);
            gl.uniform_1_f32(place("u_imageAspectRatio").as_ref(), self.cover_ratio);
            for (name, value) in &self.values {
                let Some(place) = place(name) else { continue };
                match value {
                    Value::Number(value) => gl.uniform_1_f32(Some(&place), *value),
                    Value::Vector(value) if value.len() == 3 => {
                        gl.uniform_3_f32_slice(Some(&place), value)
                    }
                    Value::Vector(value) => gl.uniform_4_f32_slice(Some(&place), value),
                    Value::Colors(value) => {
                        gl.uniform_4_f32_slice(Some(&place), value.as_flattened())
                    }
                }
            }
            for (unit, name, texture) in [
                (0, "u_noiseTexture", Some(self.noise)),
                (1, "u_image", self.cover),
            ] {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_texture(glow::TEXTURE_2D, texture);
                gl.uniform_1_i32(place(name).as_ref(), unit as i32);
            }
            gl.active_texture(glow::TEXTURE0);
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.corners));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
            gl.draw_arrays(glow::TRIANGLES, 0, 6);
        }
    }

    fn transparent(&self) -> bool {
        self.style == "pulsing-border"
    }

    fn dispose(&mut self, gl: &glow::Context) {
        unsafe {
            gl.delete_program(self.program);
            gl.delete_buffer(self.corners);
            gl.delete_texture(self.noise);
            if let Some(cover) = self.cover.take() {
                gl.delete_texture(cover);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `gen-scenes.mjs` writes what the Svelte app passes to each shader.
    #[test]
    fn uniforms_match_the_svelte_app() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("shaders/uniforms.json")).unwrap();
        for (style, cases) in golden.as_object().unwrap() {
            for case in cases.as_array().unwrap() {
                let palette: Vec<u32> = case["palette"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|color| u32::from_str_radix(&color.as_str().unwrap()[1..], 16).unwrap())
                    .collect();
                let (ours, speed) = uniforms(style, &palette);
                assert!(
                    (speed as f64 - case["speed"].as_f64().unwrap()).abs() < 1e-5,
                    "{style} speed"
                );
                let theirs = case["uniforms"].as_object().unwrap();
                assert_eq!(
                    ours.len(),
                    theirs.len(),
                    "{style}: {:?}",
                    theirs.keys().collect::<Vec<_>>()
                );
                for (name, value) in &ours {
                    let ours: Vec<f32> = match value {
                        Value::Number(value) => vec![*value],
                        Value::Vector(value) => value.clone(),
                        Value::Colors(value) => value.as_flattened().to_vec(),
                    };
                    let mut numbers = Vec::new();
                    flatten(&theirs[*name], &mut numbers);
                    assert_eq!(ours.len(), numbers.len(), "{style} {name}");
                    for (a, b) in ours.iter().zip(&numbers) {
                        assert!(
                            (a - b).abs() < 2e-3 * b.abs().max(1.0),
                            "{style} {name}: {a} is not {b}"
                        );
                    }
                }
            }
        }
    }

    fn flatten(value: &serde_json::Value, into: &mut Vec<f32>) {
        match value {
            serde_json::Value::Array(items) => items.iter().for_each(|item| flatten(item, into)),
            other => into.push(other.as_f64().unwrap() as f32),
        }
    }

    #[test]
    fn colors_fade_through_the_middle() {
        assert_eq!(
            mix_palette(&[0x000000], &[0xffffff, 0x000000], 0.5),
            [0x808080, 0x000000]
        );
        let from = palette_uniforms("mesh-gradient", &[0, 0, 0, 0]);
        let to = palette_uniforms("mesh-gradient", &[0xffffff; 5]);
        let half = between(&from, &to, 0.5);
        assert_eq!(half["u_colorsCount"], Value::Number(4.5));
        assert_eq!(
            half["u_colors"],
            Value::Colors(vec![[0.5, 0.5, 0.5, 1.0]; 5])
        );
    }
}
