//! The styles with a 3D scene, ported from `src/lib/threeBackground.ts` and
//! `src/lib/threeVisualizers.ts`. Light, fog and color handling follow three.js.
use super::{gl, Cover, Look, Random, Style, Viewport, FIXED_RANDOM};
use glow::HasContext;
use std::{
    f32::consts::{PI, TAU},
    time::Duration,
};

pub const STYLES: [&str; 11] = [
    "cosmos", "warp", "prism", "horizon", "spectrum", "bokeh", "ripple", "helix", "rain", "embers",
    "lattice",
];

type Vec3 = [f32; 3];

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: Vec3, by: f32) -> Vec3 {
    a.map(|part| part * by)
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    add(a, scale(b, -1.0))
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn normalize(a: Vec3) -> Vec3 {
    scale(a, 1.0 / dot(a, a).sqrt())
}
fn lerp(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// Columns, like OpenGL.
#[derive(Clone, Copy)]
struct Mat4([f32; 16]);

impl Mat4 {
    const UNIT: Mat4 = Mat4([
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);

    fn then(self, inner: Mat4) -> Mat4 {
        let (a, b) = (self.0, inner.0);
        let mut out = [0.0; 16];
        for column in 0..4 {
            for row in 0..4 {
                out[column * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[column * 4 + k]).sum();
            }
        }
        Mat4(out)
    }
    fn at(position: Vec3) -> Mat4 {
        let mut out = Self::UNIT;
        out.0[12..15].copy_from_slice(&position);
        out
    }
    fn sized([x, y, z]: Vec3) -> Mat4 {
        let mut out = Self::UNIT;
        (out.0[0], out.0[5], out.0[10]) = (x, y, z);
        out
    }
    /// Euler angles in the order three.js uses, x then y then z.
    fn turned([x, y, z]: Vec3) -> Mat4 {
        let ((sx, cx), (sy, cy), (sz, cz)) = (x.sin_cos(), y.sin_cos(), z.sin_cos());
        let turn_x = Mat4([
            1., 0., 0., 0., 0., cx, sx, 0., 0., -sx, cx, 0., 0., 0., 0., 1.,
        ]);
        let turn_y = Mat4([
            cy, 0., -sy, 0., 0., 1., 0., 0., sy, 0., cy, 0., 0., 0., 0., 1.,
        ]);
        let turn_z = Mat4([
            cz, sz, 0., 0., -sz, cz, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]);
        turn_x.then(turn_y).then(turn_z)
    }
    fn perspective(fov: f32, aspect: f32) -> Mat4 {
        let (near, far) = (0.1, 400.0);
        let f = 1.0 / (fov.to_radians() / 2.0).tan();
        let depth = 1.0 / (near - far);
        Mat4([
            f / aspect,
            0.,
            0.,
            0.,
            0.,
            f,
            0.,
            0.,
            0.,
            0.,
            (far + near) * depth,
            -1.,
            0.,
            0.,
            2. * far * near * depth,
            0.,
        ])
    }
    fn looking(from: Vec3, at: Vec3) -> Mat4 {
        let z = normalize(sub(from, at));
        let x = normalize(cross([0., 1., 0.], z));
        let y = cross(z, x);
        Mat4([
            x[0],
            y[0],
            z[0],
            0.,
            x[1],
            y[1],
            z[1],
            0.,
            x[2],
            y[2],
            z[2],
            0.,
            -dot(x, from),
            -dot(y, from),
            -dot(z, from),
            1.,
        ])
    }
    fn apply(&self, p: Vec3) -> Vec3 {
        [0, 1, 2]
            .map(|row| (0..3).map(|k| self.0[k * 4 + row] * p[k]).sum::<f32>() + self.0[12 + row])
    }
}

fn to_linear(part: f32) -> f32 {
    if part < 0.04045 {
        part * 0.077_399_38
    } else {
        (part * 0.947_867_3 + 0.052_132_7).powf(2.4)
    }
}

fn to_srgb(part: f32) -> f32 {
    if part < 0.003_130_8 {
        part * 12.92
    } else {
        1.055 * part.powf(0.41666) - 0.055
    }
}

fn color(hex: u32) -> Vec3 {
    [16, 8, 0].map(|shift| to_linear((hex >> shift & 255) as f32 / 255.0))
}

/// The four scene colors. The Svelte app converts them to linear light twice.
fn palette_colors(palette: &[u32]) -> [Vec3; 4] {
    let palette = if palette.is_empty() {
        &[0x7dd3fc, 0xc084fc, 0xfb7185, 0x071018][..]
    } else {
        palette
    };
    [0, 1, 2, 3].map(|index| color(palette[index.min(palette.len() - 1)]).map(to_linear))
}

#[derive(Clone, Copy, PartialEq)]
enum Blend {
    Normal,
    Add,
}

#[derive(Clone, Copy, PartialEq)]
enum Fog {
    None,
    Exp2(f32),
    Linear(f32, f32),
}

/// Triangles, lines or points: position, normal, color and point size per vertex.
#[derive(Clone, Default)]
struct Mesh {
    vertices: Vec<f32>,
}

const STRIDE: usize = 10;

impl Mesh {
    fn push(&mut self, position: Vec3, normal: Vec3, color: Vec3, size: f32) {
        self.vertices.extend(position);
        self.vertices.extend(normal);
        self.vertices.extend(color);
        self.vertices.push(size);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Shader {
    /// One color, times the color of the vertex.
    Flat,
    /// Lit by the three lights of the crystals.
    Phong,
    /// Soft round points. The number is the size factor, and the color factor follows.
    Points(f32, f32),
    /// A soft round picture that faces the camera.
    Sprite,
    Sky,
    Ground,
    Sun,
}

struct Object<'a> {
    mesh: &'a Mesh,
    mode: u32,
    shader: Shader,
    model: Mat4,
    /// Center used for drawing far things first.
    center: Vec3,
    color: Vec3,
    opacity: f32,
    blend: Blend,
    fog: bool,
    depth_write: bool,
    two_sided: bool,
}

const VERTEX: &str = "
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec3 tint;
layout(location = 3) in float size;
uniform mat4 model, view, projection;
uniform float pointFactor;
out vec3 vColor; out vec3 vPos; out vec3 vNormal; out vec3 vView; out float vDepth; out vec2 vUv;
void main() {
  vec4 at = view * model * vec4(position, 1.0);
#ifdef SPRITE
  at = view * model * vec4(0.0, 0.0, 0.0, 1.0);
  at.xy += position.xy * vec2(length(model[0].xyz), length(model[1].xyz));
#endif
  vUv = position.xy + 0.5;
  vColor = tint; vPos = position; vView = -at.xyz; vDepth = -at.z;
  vNormal = mat3(view) * mat3(model) * normal;
  gl_PointSize = size * (pointFactor / max(1.0, -at.z));
  gl_Position = projection * at;
}";

const FRAGMENT: &str = "
in vec3 vColor; in vec3 vPos; in vec3 vNormal; in vec3 vView; in float vDepth; in vec2 vUv;
uniform vec3 color; uniform float opacity; uniform sampler2D glow; uniform float pointGain;
uniform int fogKind; uniform vec2 fogRange; uniform vec3 fogColor; uniform float time;
uniform vec3 paletteA, paletteB, paletteC, paletteD;
uniform vec3 lightAt[3]; uniform vec3 lightColor[3]; uniform vec2 lightReach[3];
out vec4 result;
const float PI_INVERSE = 0.3183098861837907;
vec3 srgb(vec3 v) {
  return mix(pow(max(v, 0.0), vec3(0.41666)) * 1.055 - 0.055, v * 12.92, vec3(lessThanEqual(v, vec3(0.0031308))));
}
void finish(vec3 light, float alpha) {
  vec3 shown = srgb(light);
  if (fogKind == 1) shown = mix(shown, fogColor, 1.0 - exp(-fogRange.x * fogRange.x * vDepth * vDepth));
  if (fogKind == 2) shown = mix(shown, fogColor, smoothstep(fogRange.x, fogRange.y, vDepth));
  result = vec4(shown, alpha);
}
void main() {
#if defined(FLAT)
  finish(color * vColor, opacity);
#elif defined(SPRITE)
  vec4 texel = texture(glow, vUv);
  finish(color * texel.rgb, opacity * texel.a);
#elif defined(POINTS)
  float a = texture(glow, gl_PointCoord).a;
  if (a < 0.02) discard;
  result = vec4(vColor * pointGain, a);
#elif defined(PHONG)
  vec3 n = normalize(vNormal), eye = normalize(vView);
  vec3 sum = color * PI_INVERSE * 0.22 + color * 0.08;
  for (int i = 0; i < 3; i++) {
    vec3 to = lightAt[i] + vView;
    float distance = length(to);
    vec3 l = to / distance;
    float edge = clamp(1.0 - pow(distance / lightReach[i].x, 4.0), 0.0, 1.0);
    vec3 light = lightColor[i] * lightReach[i].y / max(distance * distance, 0.01) * edge * edge * clamp(dot(n, l), 0.0, 1.0);
    vec3 h = normalize(l + eye);
    float nh = clamp(dot(n, h), 0.0, 1.0), vh = clamp(dot(eye, h), 0.0, 1.0);
    float fresnel = exp2((-5.55473 * vh - 6.98316) * vh);
    float shine = (0.0056053917 * (1.0 - fresnel) + fresnel) * 0.25 * PI_INVERSE * 46.0 * pow(nh, 90.0);
    sum += light * (color * PI_INVERSE + shine);
  }
  finish(sum, opacity);
#elif defined(SKY)
  vec3 n = normalize(vPos);
  float h = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
  vec3 col = mix(paletteB, paletteD, smoothstep(0.35, 1.0, h));
  float sun = 1.0 - smoothstep(0.0, 0.18, length(n.xy - vec2(0.0, 0.12)));
  col += paletteA * sun * 0.35;
  result = vec4(col, 1.0);
#elif defined(GROUND)
  vec2 uv = vec2(vPos.x, vPos.z + time * 9.0);
  vec2 cell = abs(fract(uv / 3.6) - 0.5);
  float line = min(cell.x, cell.y);
  float grid = 1.0 - smoothstep(0.0, 0.045, line);
  float depth = length(vPos.xz);
  float fade = 1.0 - smoothstep(12.0, 78.0, depth);
  vec3 col = mix(paletteD * 0.22, paletteA, grid * fade);
  col = mix(col, paletteB * 0.18, smoothstep(18.0, 88.0, depth));
  result = vec4(col, 1.0);
#elif defined(SUN)
  vec2 p = vPos.xy / 11.0;
  vec2 uv = p * 0.5 + 0.5;
  if (dot(p, p) > 1.0) discard;
  vec3 col = mix(paletteA, paletteC, smoothstep(0.15, 0.95, 1.0 - uv.y));
  if (uv.y < 0.52) col *= 0.35 + 0.65 * step(0.45, fract(uv.y * 18.0));
  result = vec4(col, 1.0);
#endif
}";

const SHADERS: [&str; 7] = ["FLAT", "PHONG", "POINTS", "SPRITE", "SKY", "GROUND", "SUN"];

struct Camera {
    fov: f32,
    from: Vec3,
    at: Vec3,
}

struct Three {
    programs: Vec<glow::Program>,
    glow: glow::Texture,
    buffer: glow::Buffer,
    scene: Box<dyn Scene>,
    /// How much of the darkest cover color is in the background.
    tint: f32,
    from: [Vec3; 4],
    to: [Vec3; 4],
    shown: [Vec3; 4],
    fade: f32,
    fade_seconds: f32,
    elapsed: f32,
}

struct Tick<'a> {
    step: f32,
    elapsed: f32,
    colors: [Vec3; 4],
    fading: bool,
    bands: Option<&'a [f32]>,
}

trait Scene {
    fn fog(&self) -> Fog;
    fn update(&mut self, tick: &Tick) -> Camera;
    fn objects(&self) -> Vec<Object<'_>>;
    /// Position, color, reach and strength.
    fn lights(&self) -> [(Vec3, Vec3, f32, f32); 3] {
        [([0.0; 3], [0.0; 3], 1.0, 0.0); 3]
    }
}

pub fn create(gl: &glow::Context, look: &Look) -> Result<Box<dyn Style>, String> {
    let mut random = Random::new(look.frozen.map(|_| FIXED_RANDOM));
    let colors = palette_colors(&look.palette);
    let scene: Box<dyn Scene> = match look.style.as_str() {
        "cosmos" => Box::new(Cosmos::new(&colors, &mut random)),
        "warp" => Box::new(Warp::new(&colors, random)),
        "prism" => Box::new(Prism::new(&mut random)),
        "spectrum" => Box::new(Spectrum::new()),
        "bokeh" => Box::new(Bokeh::new(&mut random)),
        "ripple" => Box::new(Ripple::new()),
        "helix" => Box::new(Helix::new()),
        "rain" => Box::new(Rain::new(random)),
        "embers" => Box::new(Embers::new(random)),
        "lattice" => Box::new(Lattice::new()),
        _ => Box::new(Horizon::new()),
    };
    let programs = SHADERS
        .iter()
        .map(|name| {
            gl::program(
                gl,
                &format!("#define {name}\n{VERTEX}"),
                &format!("#define {name}\n{FRAGMENT}"),
            )
        })
        .collect::<Result<_, _>>()?;
    unsafe {
        let glow = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(glow));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::SRGB8_ALPHA8 as i32,
            128,
            128,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&glow_picture())),
        );
        gl.generate_mipmap(glow::TEXTURE_2D);
        for (name, value) in [
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        Ok(Box::new(Three {
            programs,
            glow,
            buffer: gl.create_buffer()?,
            scene,
            tint: if matches!(look.style.as_str(), "horizon" | "warp") {
                0.18
            } else {
                0.07
            },
            from: colors,
            to: colors,
            shown: colors,
            fade: 1.0,
            fade_seconds: 0.7,
            elapsed: 0.0,
        }))
    }
}

/// White that gets clearer towards the edge.
fn glow_picture() -> Vec<u8> {
    (0..128 * 128)
        .flat_map(|index| {
            let (x, y) = ((index % 128) as f32 - 63.5, (index / 128) as f32 - 63.5);
            let t = (x.hypot(y) / 64.0).min(1.0);
            let alpha = if t < 0.28 {
                1.0 - 0.55 * t / 0.28
            } else {
                0.45 * (1.0 - (t - 0.28) / 0.72)
            };
            [255, 255, 255, (alpha * 255.0).round() as u8]
        })
        .collect()
}

impl Three {
    fn paint(
        &self,
        gl: &glow::Context,
        object: &Object,
        view: &Mat4,
        projection: &Mat4,
        fog: Fog,
        fog_color: Vec3,
    ) {
        let index = match object.shader {
            Shader::Flat => 0,
            Shader::Phong => 1,
            Shader::Points(..) => 2,
            Shader::Sprite => 3,
            Shader::Sky => 4,
            Shader::Ground => 5,
            Shader::Sun => 6,
        };
        let program = self.programs[index];
        unsafe {
            gl.use_program(Some(program));
            let place = |name: &str| gl.get_uniform_location(program, name);
            let matrix = |name: &str, matrix: &Mat4| {
                gl.uniform_matrix_4_f32_slice(place(name).as_ref(), false, &matrix.0);
            };
            matrix("model", &object.model);
            matrix("view", view);
            matrix("projection", projection);
            let vector = |name: &str, v: Vec3| gl.uniform_3_f32_slice(place(name).as_ref(), &v);
            vector("color", object.color);
            vector("fogColor", fog_color);
            for (name, color) in ["paletteA", "paletteB", "paletteC", "paletteD"]
                .into_iter()
                .zip(self.shown)
            {
                vector(name, color);
            }
            gl.uniform_1_f32(place("opacity").as_ref(), object.opacity);
            gl.uniform_1_f32(place("time").as_ref(), self.elapsed);
            let (kind, range) = match fog {
                Fog::Exp2(density) if object.fog => (1, [density, 0.0]),
                Fog::Linear(near, far) if object.fog => (2, [near, far]),
                _ => (0, [0.0; 2]),
            };
            gl.uniform_1_i32(place("fogKind").as_ref(), kind);
            gl.uniform_2_f32(place("fogRange").as_ref(), range[0], range[1]);
            if let Shader::Points(factor, gain) = object.shader {
                gl.uniform_1_f32(place("pointFactor").as_ref(), factor);
                gl.uniform_1_f32(place("pointGain").as_ref(), gain);
            }
            if object.shader == Shader::Phong {
                for (i, (at, color, reach, strength)) in self.scene.lights().into_iter().enumerate()
                {
                    vector(&format!("lightAt[{i}]"), view.apply(at));
                    vector(&format!("lightColor[{i}]"), color);
                    gl.uniform_2_f32(place(&format!("lightReach[{i}]")).as_ref(), reach, strength);
                }
            }
            gl.uniform_1_i32(place("glow").as_ref(), 0);
            match object.blend {
                Blend::Normal => gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA),
                Blend::Add => gl.blend_func(glow::SRC_ALPHA, glow::ONE),
            }
            gl.depth_mask(object.depth_write);
            if object.two_sided {
                gl.disable(glow::CULL_FACE)
            } else {
                gl.enable(glow::CULL_FACE)
            }
            let vertices = &object.mesh.vertices;
            let bytes = std::slice::from_raw_parts(
                vertices.as_ptr().cast::<u8>(),
                size_of_val(&vertices[..]),
            );
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STREAM_DRAW);
            for (slot, size, offset) in [(0, 3, 0), (1, 3, 3), (2, 3, 6), (3, 1, 9)] {
                gl.enable_vertex_attrib_array(slot);
                gl.vertex_attrib_pointer_f32(
                    slot,
                    size,
                    glow::FLOAT,
                    false,
                    STRIDE as i32 * 4,
                    offset * 4,
                );
            }
            gl.draw_arrays(object.mode, 0, (vertices.len() / STRIDE) as i32);
        }
    }
}

impl Style for Three {
    fn set_palette(&mut self, palette: &[u32], fade: Duration) {
        self.from = self.shown;
        self.to = palette_colors(palette);
        self.fade = 0.0;
        self.fade_seconds = fade.as_secs_f32().max(0.2);
    }

    fn set_cover(&mut self, _: &glow::Context, _: Option<&Cover>) {}

    fn draw(
        &mut self,
        gl: &glow::Context,
        view: Viewport,
        _: f32,
        step: f32,
        bands: Option<&[f32]>,
    ) {
        self.elapsed += step;
        let fading = self.fade < 1.0;
        if fading {
            self.fade = (self.fade + step / self.fade_seconds).min(1.0);
            let t = self.fade * self.fade * (3.0 - 2.0 * self.fade);
            self.shown = [0, 1, 2, 3].map(|i| lerp(self.from[i], self.to[i], t));
        }
        let background = lerp(color(0x05070c), self.shown[3], self.tint).map(to_srgb);
        let tick = Tick {
            step,
            elapsed: self.elapsed,
            colors: self.shown,
            fading,
            bands,
        };
        let camera = self.scene.update(&tick);
        let look = Mat4::looking(camera.from, camera.at);
        let projection = Mat4::perspective(camera.fov, view.width as f32 / view.height as f32);
        unsafe {
            gl.depth_mask(true);
            gl.clear_color(background[0], background[1], background[2], 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.enable(glow::BLEND);
            gl.enable(glow::PROGRAM_POINT_SIZE);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.glow));
        }
        let mut objects = self.scene.objects();
        // Far things first; what is equally far keeps its order.
        objects.sort_by(|a, b| look.apply(a.center)[2].total_cmp(&look.apply(b.center)[2]));
        let (solid, clear): (Vec<_>, Vec<_>) = objects
            .into_iter()
            .partition(|object| matches!(object.shader, Shader::Sky | Shader::Ground));
        for object in solid.iter().chain(&clear) {
            self.paint(gl, object, &look, &projection, self.scene.fog(), background);
        }
        unsafe {
            gl.depth_mask(true);
            gl.disable(glow::PROGRAM_POINT_SIZE);
        }
    }

    fn max_scale(&self) -> f32 {
        1.5
    }

    fn dispose(&mut self, gl: &glow::Context) {
        unsafe {
            for program in &self.programs {
                gl.delete_program(*program);
            }
            gl.delete_texture(self.glow);
            gl.delete_buffer(self.buffer);
        }
    }
}

// ---- Shapes ----

const WHITE: Vec3 = [1.0; 3];

/// Triangles of a solid with corners at `radius`, one normal per face.
fn solid(corners: &[Vec3], faces: &[usize], radius: f32) -> Mesh {
    let mut mesh = Mesh::default();
    for face in faces.as_chunks::<3>().0 {
        let points = [face[0], face[1], face[2]].map(|i| scale(normalize(corners[i]), radius));
        let normal = normalize(cross(sub(points[1], points[0]), sub(points[2], points[0])));
        points
            .into_iter()
            .for_each(|point| mesh.push(point, normal, WHITE, 0.0));
    }
    mesh
}

fn edges(corners: &[Vec3], faces: &[usize], radius: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let mut seen = Vec::new();
    for face in faces.as_chunks::<3>().0 {
        for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
            let edge = (a.min(b), a.max(b));
            if !seen.contains(&edge) {
                seen.push(edge);
                for i in [a, b] {
                    mesh.push(scale(normalize(corners[i]), radius), [0.0; 3], WHITE, 0.0);
                }
            }
        }
    }
    mesh
}

const T: f32 = std::f32::consts::GOLDEN_RATIO;
const ICOSAHEDRON: ([Vec3; 12], [usize; 60]) = (
    [
        [-1., T, 0.],
        [1., T, 0.],
        [-1., -T, 0.],
        [1., -T, 0.],
        [0., -1., T],
        [0., 1., T],
        [0., -1., -T],
        [0., 1., -T],
        [T, 0., -1.],
        [T, 0., 1.],
        [-T, 0., -1.],
        [-T, 0., 1.],
    ],
    [
        0, 11, 5, 0, 5, 1, 0, 1, 7, 0, 7, 10, 0, 10, 11, 1, 5, 9, 5, 11, 4, 11, 10, 2, 10, 7, 6, 7,
        1, 8, 3, 9, 4, 3, 4, 2, 3, 2, 6, 3, 6, 8, 3, 8, 9, 4, 9, 5, 2, 4, 11, 6, 2, 10, 8, 6, 7, 9,
        8, 1,
    ],
);
const OCTAHEDRON: ([Vec3; 6], [usize; 24]) = (
    [
        [1., 0., 0.],
        [-1., 0., 0.],
        [0., 1., 0.],
        [0., -1., 0.],
        [0., 0., 1.],
        [0., 0., -1.],
    ],
    [
        0, 2, 4, 0, 4, 3, 0, 3, 5, 0, 5, 2, 1, 2, 5, 1, 5, 3, 1, 3, 4, 1, 4, 2,
    ],
);
const TETRAHEDRON: ([Vec3; 4], [usize; 12]) = (
    [[1., 1., 1.], [-1., -1., 1.], [-1., 1., -1.], [1., -1., -1.]],
    [2, 1, 0, 0, 3, 2, 1, 3, 0, 2, 3, 1],
);

fn sphere(radius: f32, columns: usize, rows: usize) -> Mesh {
    let point = |column: usize, row: usize| {
        let (u, v) = (
            column as f32 / columns as f32 * TAU,
            row as f32 / rows as f32 * PI,
        );
        [
            -radius * u.cos() * v.sin(),
            radius * v.cos(),
            radius * u.sin() * v.sin(),
        ]
    };
    let mut mesh = Mesh::default();
    for row in 0..rows {
        for column in 0..columns {
            let (a, b) = (point(column + 1, row), point(column, row));
            let (c, d) = (point(column, row + 1), point(column + 1, row + 1));
            for corner in [a, b, d, b, c, d] {
                mesh.push(corner, [0.0; 3], WHITE, 0.0);
            }
        }
    }
    mesh
}

/// A square of 1 by 1 for glows.
fn square() -> Mesh {
    let mut mesh = Mesh::default();
    for [x, y] in [
        [-0.5, -0.5],
        [0.5, -0.5],
        [0.5, 0.5],
        [-0.5, -0.5],
        [0.5, 0.5],
        [-0.5, 0.5],
    ] {
        mesh.push([x, y, 0.0], [0.0; 3], WHITE, 0.0);
    }
    mesh
}

fn glow_sprite(
    mesh: &Mesh,
    at: Vec3,
    size: [f32; 2],
    color: Vec3,
    opacity: f32,
    blend: Blend,
) -> Object<'_> {
    Object {
        mesh,
        mode: glow::TRIANGLES,
        shader: Shader::Sprite,
        model: Mat4::at(at).then(Mat4::sized([size[0], size[1], 1.0])),
        center: at,
        color,
        opacity,
        blend,
        fog: true,
        depth_write: false,
        two_sided: true,
    }
}

fn lines(mesh: &Mesh, model: Mat4, color: Vec3, opacity: f32) -> Object<'_> {
    Object {
        mesh,
        mode: glow::LINES,
        shader: Shader::Flat,
        model,
        center: model.apply([0.0; 3]),
        color,
        opacity,
        blend: Blend::Normal,
        fog: true,
        depth_write: true,
        two_sided: true,
    }
}

// ---- Scenes ----

struct Cosmos {
    points: Mesh,
    square: Mesh,
    turn: f32,
    core: Vec3,
}

impl Cosmos {
    fn new(colors: &[Vec3; 4], random: &mut Random) -> Self {
        let mut points = Mesh::default();
        for i in 0..3200 {
            let radius = random.next().powf(0.52) * 44.0;
            let spin = radius * 0.46 + (i % 3) as f32 * TAU / 3.0;
            let spread = (random.next() - 0.5) * (1.4 + radius * 0.07);
            let at = [
                spin.cos() * radius + (spin + 1.2).cos() * spread,
                (random.next() - 0.5) * (1.1 + (1.0 - radius / 44.0) * 5.5),
                spin.sin() * radius + (spin + 1.2).sin() * spread,
            ];
            let mix = random.next();
            let tint = if mix < 0.45 {
                0
            } else if mix < 0.8 {
                1
            } else {
                2
            };
            points.push(at, [0.0; 3], colors[tint], 4.0 + random.next() * 18.0);
        }
        Self {
            points,
            square: square(),
            turn: 0.0,
            core: colors[0],
        }
    }
}

impl Scene for Cosmos {
    fn fog(&self) -> Fog {
        Fog::Exp2(0.018)
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        self.turn += tick.step * 0.045;
        self.core = tick.colors[0];
        if tick.fading {
            for (i, vertex) in self
                .points
                .vertices
                .as_chunks_mut::<STRIDE>()
                .0
                .iter_mut()
                .enumerate()
            {
                let tint = [0, 0, 0, 0, 0, 1, 1, 1, 2, 2][i % 10];
                vertex[6..9].copy_from_slice(&tick.colors[tint]);
            }
        }
        let t = tick.elapsed;
        Camera {
            fov: 60.0,
            from: [(t * 0.045).sin() * 5.5, 8.2 + (t * 0.03).cos() * 1.4, 24.0],
            at: [0.0; 3],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        vec![
            Object {
                mesh: &self.points,
                mode: glow::POINTS,
                shader: Shader::Points(280.0, 1.08),
                model: Mat4::turned([0.0, self.turn, 0.0]),
                center: [0.0; 3],
                color: WHITE,
                opacity: 1.0,
                blend: Blend::Add,
                fog: false,
                depth_write: false,
                two_sided: true,
            },
            glow_sprite(
                &self.square,
                [0.0; 3],
                [11.0, 11.0],
                self.core,
                0.42,
                Blend::Add,
            ),
        ]
    }
}

struct Warp {
    streaks: Vec<(f32, f32)>,
    mesh: Mesh,
    random: Random,
}

impl Warp {
    fn new(colors: &[Vec3; 4], mut random: Random) -> Self {
        let mut mesh = Mesh::default();
        let mut streaks = Vec::new();
        for _ in 0..900 {
            let (radius, speed, [from, to]) = Self::place(&mut random);
            streaks.push((radius, speed));
            mesh.push(from, [0.0; 3], WHITE, 0.0);
            mesh.push(to, [0.0; 3], WHITE, 0.0);
        }
        let mut warp = Self {
            streaks,
            mesh,
            random,
        };
        warp.tint(colors);
        warp
    }
    fn place(random: &mut Random) -> (f32, f32, [Vec3; 2]) {
        let angle = random.next() * TAU;
        let radius = 0.8 + random.next() * 16.0;
        let depth = -6.0 - random.next() * 90.0;
        let speed = 22.0 + random.next() * 38.0;
        let (x, y) = (angle.cos() * radius, angle.sin() * radius);
        (
            radius,
            speed,
            [[x, y, depth], [x, y, depth - 0.35 - speed * 0.045]],
        )
    }
    fn tint(&mut self, colors: &[Vec3; 4]) {
        for (line, (radius, _)) in self
            .mesh
            .vertices
            .as_chunks_mut::<{ STRIDE * 2 }>()
            .0
            .iter_mut()
            .zip(&self.streaks)
        {
            let tint = colors[if *radius < 5.0 {
                0
            } else if *radius < 10.0 {
                1
            } else {
                2
            }];
            line[6..9].copy_from_slice(&tint);
            line[STRIDE + 6..STRIDE + 9].copy_from_slice(&scale(tint, 0.15));
        }
    }
}

impl Scene for Warp {
    fn fog(&self) -> Fog {
        Fog::Linear(8.0, 95.0)
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        for (line, streak) in self
            .mesh
            .vertices
            .as_chunks_mut::<{ STRIDE * 2 }>()
            .0
            .iter_mut()
            .zip(&mut self.streaks)
        {
            let z = line[2] + streak.1 * tick.step;
            if z > -2.0 {
                let (radius, speed, [from, to]) = Self::place(&mut self.random);
                *streak = (radius, speed);
                line[..3].copy_from_slice(&from);
                line[STRIDE..STRIDE + 3].copy_from_slice(&to);
            } else {
                line[2] = z;
                line[STRIDE + 2] = z - 0.35 - streak.1 * 0.045;
            }
        }
        if tick.fading {
            self.tint(&tick.colors);
        }
        Camera {
            fov: 70.0,
            from: [0.0; 3],
            at: [0.0, 0.0, -1.0],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        vec![Object {
            blend: Blend::Add,
            depth_write: false,
            ..lines(&self.mesh, Mat4::UNIT, WHITE, 0.9)
        }]
    }
}

struct Crystal {
    mesh: Mesh,
    edges: Mesh,
    rest: Vec3,
    turn: Vec3,
    model: Mat4,
}

struct Prism {
    crystals: Vec<Crystal>,
    turn: f32,
    colors: [Vec3; 4],
}

impl Prism {
    fn new(random: &mut Random) -> Self {
        let (corners, faces) = &ICOSAHEDRON;
        let crystals = [
            (2.4, [0., 0., 0.]),
            (1.1, [4.2, 1.6, -1.4]),
            (0.85, [-3.8, -1.2, 1.8]),
            (0.7, [2.4, -2.2, 3.1]),
            (0.95, [-2.6, 2.4, -3.2]),
            (0.55, [5.1, -0.6, 2.2]),
            (0.6, [-4.8, 0.8, -2.4]),
        ]
        .map(|(size, rest)| Crystal {
            mesh: solid(corners, faces, size),
            edges: edges(corners, faces, size),
            rest,
            turn: [random.next() * PI, random.next() * PI, 0.0],
            model: Mat4::UNIT,
        });
        Self {
            crystals: crystals.into(),
            turn: 0.0,
            colors: [WHITE; 4],
        }
    }
}

impl Scene for Prism {
    fn fog(&self) -> Fog {
        Fog::Exp2(0.035)
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        let t = tick.elapsed;
        self.turn += tick.step * 0.16;
        self.colors = tick.colors;
        let group = Mat4::turned([(t * 0.18).sin() * 0.1, self.turn, 0.0]);
        for (index, crystal) in self.crystals.iter_mut().enumerate() {
            let i = index as f32;
            crystal.turn[1] += tick.step * (0.22 + i * 0.04);
            crystal.turn[0] += tick.step * 0.08;
            let at = add(
                crystal.rest,
                [
                    (t * 0.35 + i).sin() * 0.35,
                    (t * 0.42 + i * 0.7).cos() * 0.45,
                    0.0,
                ],
            );
            crystal.model = group.then(Mat4::at(at)).then(Mat4::turned(crystal.turn));
        }
        Camera {
            fov: 60.0,
            from: [(t * 0.14).sin() * 2.4, 2.4 + (t * 0.09).cos() * 0.7, 14.0],
            at: [0.0; 3],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        let mut objects = Vec::new();
        for (index, crystal) in self.crystals.iter().enumerate() {
            objects.push(Object {
                mode: glow::TRIANGLES,
                shader: Shader::Phong,
                two_sided: false,
                ..lines(&crystal.mesh, crystal.model, self.colors[index % 3], 0.82)
            });
            objects.push(lines(
                &crystal.edges,
                crystal.model,
                self.colors[(index + 1) % 3],
                0.35,
            ));
        }
        objects
    }
    fn lights(&self) -> [(Vec3, Vec3, f32, f32); 3] {
        [
            ([6., 8., 8.], self.colors[0], 40.0, 4.2),
            ([-8., -2., 4.], self.colors[1], 36.0, 2.8),
            ([0., 4., -10.], self.colors[2], 32.0, 2.2),
        ]
    }
}

struct Horizon {
    sky: Mesh,
    ground: Mesh,
    sun: Mesh,
    square: Mesh,
    halo: Vec3,
}

impl Horizon {
    fn new() -> Self {
        let (mut ground, mut sun) = (Mesh::default(), Mesh::default());
        for [x, z] in [
            [-110., -110.],
            [-110., 110.],
            [110., 110.],
            [-110., -110.],
            [110., 110.],
            [110., -110.],
        ] {
            ground.push([x, 0.0, z], [0.0; 3], WHITE, 0.0);
        }
        for i in 0..64 {
            let rim = |i: usize| {
                [
                    (i as f32 / 64.0 * TAU).cos() * 11.0,
                    (i as f32 / 64.0 * TAU).sin() * 11.0,
                    0.0,
                ]
            };
            for point in [[0.0; 3], rim(i), rim(i + 1)] {
                sun.push(point, [0.0; 3], WHITE, 0.0);
            }
        }
        Self {
            sky: sphere(120.0, 24, 16),
            ground,
            sun,
            square: square(),
            halo: WHITE,
        }
    }
}

impl Scene for Horizon {
    fn fog(&self) -> Fog {
        Fog::None
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        self.halo = tick.colors[0];
        let t = tick.elapsed;
        Camera {
            fov: 58.0,
            from: [(t * 0.08).sin() * 0.7, 2.6, 10.0],
            at: [0.0, 3.4 + (t * 0.12).sin() * 0.15, -30.0],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        let sun = [0.0, 7.2, -42.0];
        let surface = |mesh, shader, at| Object {
            mode: glow::TRIANGLES,
            shader,
            fog: false,
            depth_write: shader != Shader::Sun,
            ..lines(mesh, Mat4::at(at), WHITE, 1.0)
        };
        vec![
            surface(&self.sky, Shader::Sky, [0.0; 3]),
            surface(&self.ground, Shader::Ground, [0.0; 3]),
            surface(&self.sun, Shader::Sun, sun),
            glow_sprite(&self.square, sun, [38.0, 28.0], self.halo, 0.7, Blend::Add),
        ]
    }
}

struct Spectrum {
    bars: Mesh,
    core: Mesh,
    color: Vec3,
}

impl Spectrum {
    fn new() -> Self {
        Self {
            bars: Mesh::default(),
            core: sphere(0.55, 24, 16),
            color: WHITE,
        }
    }
}

/// Loudness for one of `count` places, interpolated between the bands.
fn sample_band(bands: Option<&[f32]>, index: usize, count: usize) -> Option<f32> {
    let bands = bands.filter(|bands| !bands.is_empty())?;
    let at = index as f32 / (count - 1).max(1) as f32 * (bands.len() - 1) as f32;
    let low = at.floor() as usize;
    let high = (low + 1).min(bands.len() - 1);
    Some(bands[low] + (bands[high] - bands[low]) * (at - low as f32))
}

impl Scene for Spectrum {
    fn fog(&self) -> Fog {
        Fog::Exp2(0.04)
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        const COUNT: usize = 56;
        let t = tick.elapsed;
        self.color = tick.colors[0];
        self.bars.vertices.clear();
        for i in 0..COUNT {
            let angle = i as f32 / COUNT as f32 * TAU + t * 0.28 * 0.18;
            let moving = 0.55 * (0.5 + 0.5 * (angle * 4.0 + t * 1.35).sin())
                + 0.35 * (0.5 + 0.5 * (angle * 7.0 - t * 0.85).sin());
            let level = sample_band(tick.bands, i, COUNT)
                .map_or(moving, |live| live * 0.82 + moving * 0.18);
            let height = 0.55 + 2.15 * level;
            let model = Mat4::at([angle.cos() * 5.4, height * 0.5, angle.sin() * 5.4])
                .then(Mat4::turned([0.0, -angle, 0.0]))
                .then(Mat4::sized([0.18, height, 0.18]));
            let tint = scale(tick.colors[i % 3], 0.62 + level * 0.28);
            // The faces in the order three.js draws them: right, left, top, bottom, front, back.
            for (across, up, out) in [
                ([0., 0., -1.], [0., 1., 0.], [1., 0., 0.]),
                ([0., 0., 1.], [0., 1., 0.], [-1., 0., 0.]),
                ([1., 0., 0.], [0., 0., -1.], [0., 1., 0.]),
                ([1., 0., 0.], [0., 0., 1.], [0., -1., 0.]),
                ([1., 0., 0.], [0., 1., 0.], [0., 0., 1.]),
                ([-1., 0., 0.], [0., 1., 0.], [0., 0., -1.]),
            ] {
                for [x, y] in [
                    [-0.5, 0.5],
                    [-0.5, -0.5],
                    [0.5, 0.5],
                    [-0.5, -0.5],
                    [0.5, -0.5],
                    [0.5, 0.5],
                ] {
                    let point = add(add(scale(across, x), scale(up, y)), scale(out, 0.5));
                    self.bars.push(model.apply(point), out, tint, 0.0);
                }
            }
        }
        Camera {
            fov: 55.0,
            from: [(t * 0.14).sin() * 1.6, 7.2, 12.5 + (t * 0.11).cos() * 0.8],
            at: [0.0, 1.4, 0.0],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        let shape = |mesh, color, opacity| Object {
            mode: glow::TRIANGLES,
            two_sided: false,
            ..lines(mesh, Mat4::UNIT, color, opacity)
        };
        vec![
            shape(&self.bars, WHITE, 0.92),
            shape(&self.core, self.color, 0.72),
        ]
    }
}

struct Orb {
    origin: Vec3,
    speed: f32,
    drift: f32,
    phase: f32,
    size: f32,
    at: Vec3,
}

struct Bokeh {
    orbs: Vec<Orb>,
    square: Mesh,
    colors: [Vec3; 4],
}

impl Bokeh {
    fn new(random: &mut Random) -> Self {
        let orbs = (0..28)
            .map(|_| {
                let origin = [16.0, 10.0, 8.0].map(|size| (random.next() - 0.5) * size);
                Orb {
                    origin,
                    size: 1.6 + random.next() * 3.8,
                    speed: 0.1 + random.next() * 0.22,
                    phase: random.next() * TAU,
                    drift: 0.0,
                    at: origin,
                }
            })
            .collect();
        Self {
            orbs,
            square: square(),
            colors: [WHITE; 4],
        }
    }
}

impl Scene for Bokeh {
    fn fog(&self) -> Fog {
        Fog::Exp2(0.028)
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        self.colors = tick.colors;
        for orb in &mut self.orbs {
            let t = tick.elapsed * orb.speed;
            orb.at = add(
                orb.origin,
                [
                    (t + orb.phase).sin() * 3.4,
                    (t * 0.72 + orb.phase).cos() * 2.4,
                    (t * 0.48 + orb.phase * 0.5).sin() * 1.8,
                ],
            );
        }
        Camera {
            fov: 60.0,
            from: [(tick.elapsed * 0.07).sin() * 0.9, 0.0, 14.0],
            at: [0.0; 3],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        glows(&self.orbs, &self.square, &self.colors, 0.78)
    }
}

fn glows<'a>(orbs: &[Orb], square: &'a Mesh, colors: &[Vec3; 4], opacity: f32) -> Vec<Object<'a>> {
    orbs.iter()
        .enumerate()
        .map(|(i, orb)| {
            glow_sprite(
                square,
                orb.at,
                [orb.size; 2],
                colors[i % 3],
                opacity,
                Blend::Normal,
            )
        })
        .collect()
}

struct Ripple {
    ring: Mesh,
    square: Mesh,
    elapsed: f32,
    colors: [Vec3; 4],
}

impl Ripple {
    fn new() -> Self {
        let mut ring = Mesh::default();
        let rim = |i: usize, radius: f32| {
            let angle = i as f32 / 72.0 * TAU;
            [angle.cos() * radius, angle.sin() * radius, 0.0]
        };
        for i in 0..72 {
            let (a, b, c, d) = (
                rim(i, 0.96),
                rim(i, 1.04),
                rim(i + 1, 1.04),
                rim(i + 1, 0.96),
            );
            for point in [a, b, d, b, c, d] {
                ring.push(point, [0.0; 3], WHITE, 0.0);
            }
        }
        Self {
            ring,
            square: square(),
            elapsed: 0.0,
            colors: [WHITE; 4],
        }
    }
}

impl Scene for Ripple {
    fn fog(&self) -> Fog {
        Fog::None
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        (self.elapsed, self.colors) = (tick.elapsed, tick.colors);
        Camera {
            fov: 60.0,
            from: [0.0, 0.0, 16.0],
            at: [0.0; 3],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        let mut objects: Vec<_> = (0..8)
            .map(|i| {
                let phase = i as f32 / 8.0;
                let age = (self.elapsed * 0.38 + phase) % 1.0;
                let size = 0.4 + age * 15.0;
                let model = Mat4::turned([0.0, 0.0, self.elapsed * 0.08 + phase])
                    .then(Mat4::sized([size, size, 1.0]));
                Object {
                    mode: glow::TRIANGLES,
                    depth_write: false,
                    ..lines(
                        &self.ring,
                        model,
                        self.colors[(phase * 3.0) as usize % 3],
                        (1.0 - age) * 0.55,
                    )
                }
            })
            .collect();
        objects.push(glow_sprite(
            &self.square,
            [0.0; 3],
            [3.2; 2],
            self.colors[0],
            0.35,
            Blend::Normal,
        ));
        objects
    }
}

struct Helix {
    points: Mesh,
    model: Mat4,
}

impl Helix {
    fn new() -> Self {
        let mut points = Mesh::default();
        for i in 0..420 {
            let t = i as f32 / 420.0 * 22.0;
            let angle = t * 1.15 + (i % 2) as f32 * PI;
            points.push(
                [angle.cos() * 2.15, t - 11.0, angle.sin() * 2.15],
                [0.0; 3],
                WHITE,
                7.0 + (i % 5) as f32,
            );
        }
        Self {
            points,
            model: Mat4::UNIT,
        }
    }
}

impl Scene for Helix {
    fn fog(&self) -> Fog {
        Fog::None
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        for (i, vertex) in self
            .points
            .vertices
            .as_chunks_mut::<STRIDE>()
            .0
            .iter_mut()
            .enumerate()
        {
            vertex[6..9].copy_from_slice(&tick.colors[i % 2]);
        }
        let t = tick.elapsed;
        self.model =
            Mat4::at([0.0, (t * 0.35).sin() * 0.6, 0.0]).then(Mat4::turned([0.0, t * 0.55, 0.0]));
        Camera {
            fov: 60.0,
            from: [0.0, 0.0, 18.0],
            at: [0.0; 3],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        vec![Object {
            mode: glow::POINTS,
            shader: Shader::Points(240.0, 1.15),
            fog: false,
            depth_write: false,
            ..lines(&self.points, self.model, WHITE, 1.0)
        }]
    }
}

struct Drop {
    at: Vec3,
    speed: f32,
    length: f32,
}

struct Rain {
    drops: Vec<Drop>,
    mesh: Mesh,
    random: Random,
}

impl Rain {
    fn new(mut random: Random) -> Self {
        let drops = (0..180)
            .map(|_| Drop {
                at: [22.0, 24.0, 14.0].map(|size| (random.next() - 0.5) * size),
                speed: 4.2 + random.next() * 6.5,
                length: 0.55 + random.next() * 1.1,
            })
            .collect();
        Self {
            drops,
            mesh: Mesh::default(),
            random,
        }
    }
}

impl Scene for Rain {
    fn fog(&self) -> Fog {
        Fog::Exp2(0.032)
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        let wind = (tick.elapsed * 0.22).sin() * 0.35;
        self.mesh.vertices.clear();
        for (i, drop) in self.drops.iter_mut().enumerate() {
            drop.at[1] -= drop.speed * tick.step;
            if drop.at[1] < -13.0 {
                drop.at = [
                    (self.random.next() - 0.5) * 22.0,
                    13.0,
                    (self.random.next() - 0.5) * 14.0,
                ];
            }
            let [x, y, z] = drop.at;
            let x = x + wind * (1.2 + z * 0.04);
            let tint = tick.colors[i % 3];
            self.mesh.push([x, y, z], [0.0; 3], tint, 0.0);
            self.mesh.push(
                [x + wind * 0.25, y - drop.length, z],
                [0.0; 3],
                scale(tint, 0.2),
                0.0,
            );
        }
        Camera {
            fov: 60.0,
            from: [(tick.elapsed * 0.06).sin() * 0.7, 0.0, 16.0],
            at: [0.0; 3],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        vec![Object {
            depth_write: false,
            ..lines(&self.mesh, Mat4::UNIT, WHITE, 0.72)
        }]
    }
}

struct Embers {
    motes: Vec<Orb>,
    square: Mesh,
    colors: [Vec3; 4],
    random: Random,
}

impl Embers {
    fn new(mut random: Random) -> Self {
        let motes = (0..90)
            .map(|_| {
                let origin = [16.0, 14.0, 10.0].map(|size| (random.next() - 0.5) * size);
                Orb {
                    origin,
                    speed: 0.55 + random.next() * 1.1,
                    drift: 0.4 + random.next() * 0.9,
                    phase: random.next() * TAU,
                    size: 0.45 + random.next() * 1.15,
                    at: origin,
                }
            })
            .collect();
        Self {
            motes,
            square: square(),
            colors: [WHITE; 4],
            random,
        }
    }
}

impl Scene for Embers {
    fn fog(&self) -> Fog {
        Fog::Exp2(0.03)
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        self.colors = tick.colors;
        let t = tick.elapsed;
        for mote in &mut self.motes {
            mote.origin[1] += mote.speed * tick.step;
            if mote.origin[1] > 8.5 {
                mote.origin = [
                    (self.random.next() - 0.5) * 16.0,
                    -7.5,
                    (self.random.next() - 0.5) * 10.0,
                ];
            }
            mote.at = add(
                mote.origin,
                [
                    (t * mote.drift + mote.phase).sin() * 1.6,
                    0.0,
                    (t * mote.drift * 0.7 + mote.phase).cos() * 0.8,
                ],
            );
        }
        Camera {
            fov: 60.0,
            from: [(t * 0.08).sin() * 1.1, 1.2, 15.0],
            at: [0.0, 1.2, 0.0],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        glows(&self.motes, &self.square, &self.colors, 0.7)
    }
}

struct Lattice {
    wires: Vec<(Mesh, Vec3, f32, f32)>,
    turn: f32,
    tilt: f32,
    colors: [Vec3; 4],
}

impl Lattice {
    fn new() -> Self {
        let mut wires = vec![
            (
                edges(&ICOSAHEDRON.0, &ICOSAHEDRON.1, 2.4),
                [0.0; 3],
                0.0,
                0.55,
            ),
            (
                edges(&OCTAHEDRON.0, &OCTAHEDRON.1, 1.35),
                [0.0; 3],
                0.0,
                0.55,
            ),
            (
                edges(&TETRAHEDRON.0, &TETRAHEDRON.1, 0.7),
                [0.0; 3],
                0.0,
                0.55,
            ),
            (
                edges(&ICOSAHEDRON.0, &ICOSAHEDRON.1, 3.8),
                [0.0; 3],
                0.0,
                0.55,
            ),
        ];
        for i in 0..8 {
            let angle = i as f32 / 8.0 * TAU;
            let at = [
                angle.cos() * 5.2,
                (angle * 2.0).sin() * 0.8,
                angle.sin() * 5.2,
            ];
            wires.push((edges(&OCTAHEDRON.0, &OCTAHEDRON.1, 0.38), at, 0.0, 0.5));
        }
        Self {
            wires,
            turn: 0.0,
            tilt: 0.0,
            colors: [WHITE; 4],
        }
    }
}

impl Scene for Lattice {
    fn fog(&self) -> Fog {
        Fog::Exp2(0.04)
    }
    fn update(&mut self, tick: &Tick) -> Camera {
        let t = tick.elapsed;
        self.colors = tick.colors;
        self.turn += tick.step * 0.18;
        self.tilt = (t * 0.16).sin() * 0.18;
        for (index, (_, _, turn, _)) in self.wires.iter_mut().enumerate() {
            *turn += tick.step * (0.12 + index as f32 * 0.015);
        }
        Camera {
            fov: 60.0,
            from: [(t * 0.12).sin() * 2.2, 1.6 + (t * 0.09).cos() * 0.6, 14.0],
            at: [0.0; 3],
        }
    }
    fn objects(&self) -> Vec<Object<'_>> {
        let group = Mat4::turned([self.tilt, self.turn, 0.0]);
        self.wires
            .iter()
            .enumerate()
            .map(|(index, (mesh, at, turn, opacity))| {
                let model = group
                    .then(Mat4::at(*at))
                    .then(Mat4::turned([0.0, *turn, 0.0]));

                lines(mesh, model, self.colors[index % 3], *opacity)
            })
            .collect()
    }
}
