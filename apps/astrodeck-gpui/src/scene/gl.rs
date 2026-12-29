//! An OpenGL context without a visible window, and a picture to draw into.
use glow::HasContext;
#[cfg(windows)]
use glutin::prelude::*;
use glutin::{
    config::ConfigTemplateBuilder,
    context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext, Version},
    display::{Display, GlDisplay},
};
use std::ffi::CString;

pub struct Canvas {
    pub gl: glow::Context,
    framebuffer: glow::Framebuffer,
    color: glow::Renderbuffer,
    depth: glow::Renderbuffer,
    size: (i32, i32),
    /// Kept alive, and current on this thread.
    _context: PossiblyCurrentContext,
    _host: Host,
}

#[cfg(windows)]
struct Host {
    _surface: glutin::surface::Surface<glutin::surface::WindowSurface>,
}
#[cfg(not(windows))]
use glutin::context::NotCurrentContext;
#[cfg(not(windows))]
struct Host;

/// WGL only makes contexts for windows. A message-only window never shows, and other programs
/// never wait for it although this thread does not answer window messages.
#[cfg(windows)]
fn context() -> Result<(Display, PossiblyCurrentContext, Host), String> {
    use glutin::display::DisplayApiPreference;
    use raw_window_handle::{
        RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
    };
    use std::num::{NonZeroIsize, NonZeroU32};
    use windows::{
        core::w,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::*,
        },
    };

    unsafe extern "system" fn message(window: HWND, kind: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(window, kind, w, l) }
    }
    let (instance, window) = unsafe {
        let instance = GetModuleHandleW(None).map_err(|error| error.to_string())?;
        // A second scene finds the class already there.
        RegisterClassW(&WNDCLASSW {
            style: CS_OWNDC,
            lpfnWndProc: Some(message),
            hInstance: instance.into(),
            lpszClassName: w!("AstroDeckScene"),
            ..Default::default()
        });
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("AstroDeckScene"),
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|error| error.to_string())?;
        (instance, window)
    };
    let mut handle =
        Win32WindowHandle::new(NonZeroIsize::new(window.0 as isize).ok_or("no window")?);
    handle.hinstance = NonZeroIsize::new(instance.0 as isize);
    let window = RawWindowHandle::Win32(handle);
    let fail = |error: glutin::error::Error| error.to_string();
    unsafe {
        let display = Display::new(
            RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
            DisplayApiPreference::Wgl(Some(window)),
        )
        .map_err(fail)?;
        let template = ConfigTemplateBuilder::new()
            .compatible_with_native_window(window)
            .build();
        let config = display
            .find_configs(template)
            .map_err(fail)?
            .next()
            .ok_or("no OpenGL config")?;
        let attributes = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
            .build(Some(window));
        let context = display.create_context(&config, &attributes).map_err(fail)?;
        let one = NonZeroU32::MIN;
        let surface = display
            .create_window_surface(
                &config,
                &glutin::surface::SurfaceAttributesBuilder::<glutin::surface::WindowSurface>::new()
                    .build(window, one, one),
            )
            .map_err(fail)?;
        let context = context.make_current(&surface).map_err(fail)?;
        Ok((display, context, Host { _surface: surface }))
    }
}

#[cfg(target_os = "linux")]
fn context() -> Result<(Display, PossiblyCurrentContext, Host), String> {
    use glutin::api::egl;
    let fail = |error: glutin::error::Error| error.to_string();
    let mut failure = "no graphics device".to_string();
    for device in egl::device::Device::query_devices().map_err(fail)? {
        let made = (|| unsafe {
            let display =
                Display::Egl(egl::display::Display::with_device(&device, None).map_err(fail)?);
            surfaceless(display)
        })();
        match made {
            Ok(made) => return Ok(made),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

#[cfg(target_os = "macos")]
fn context() -> Result<(Display, PossiblyCurrentContext, Host), String> {
    use glutin::display::DisplayApiPreference;
    use raw_window_handle::{AppKitDisplayHandle, RawDisplayHandle};
    unsafe {
        let display = Display::new(
            RawDisplayHandle::AppKit(AppKitDisplayHandle::new()),
            DisplayApiPreference::Cgl,
        )
        .map_err(|error| error.to_string())?;
        surfaceless(display)
    }
}

#[cfg(not(windows))]
unsafe fn surfaceless(display: Display) -> Result<(Display, PossiblyCurrentContext, Host), String> {
    let fail = |error: glutin::error::Error| error.to_string();
    let template = ConfigTemplateBuilder::new()
        .with_surface_type(glutin::config::ConfigSurfaceTypes::empty())
        .build();
    let config = display
        .find_configs(template)
        .map_err(fail)?
        .next()
        .ok_or("no OpenGL config")?;
    let attributes = ContextAttributesBuilder::new()
        .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
        .build(None);
    let context = display.create_context(&config, &attributes).map_err(fail)?;
    let context = match context {
        #[cfg(target_os = "linux")]
        NotCurrentContext::Egl(context) => context
            .make_current_surfaceless()
            .map(PossiblyCurrentContext::Egl),
        #[cfg(target_os = "macos")]
        NotCurrentContext::Cgl(context) => context
            .make_current_surfaceless()
            .map(PossiblyCurrentContext::Cgl),
        #[allow(unreachable_patterns)]
        _ => return Err("no OpenGL without a window".into()),
    }
    .map_err(fail)?;
    Ok((display, context, Host))
}

impl Canvas {
    pub fn new() -> Result<Self, String> {
        // Drivers do not like several first contexts at once.
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let (display, context, host) = {
            let _turn = ONE_AT_A_TIME.lock();
            context()?
        };
        unsafe {
            let gl = glow::Context::from_loader_function(|name| {
                CString::new(name).map_or(std::ptr::null(), |name| {
                    display.get_proc_address(&name).cast()
                })
            });
            let framebuffer = gl.create_framebuffer()?;
            let (color, depth) = (gl.create_renderbuffer()?, gl.create_renderbuffer()?);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            // Core profiles draw nothing without one.
            let array = gl.create_vertex_array()?;
            gl.bind_vertex_array(Some(array));
            Ok(Self {
                gl,
                framebuffer,
                color,
                depth,
                size: (0, 0),
                _context: context,
                _host: host,
            })
        }
    }

    pub fn resize(&mut self, width: i32, height: i32) -> Result<(), String> {
        let gl = &self.gl;
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            if self.size != (width, height) {
                for (buffer, format, attachment) in [
                    (self.color, glow::RGBA8, glow::COLOR_ATTACHMENT0),
                    (self.depth, glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT),
                ] {
                    gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
                    gl.renderbuffer_storage(glow::RENDERBUFFER, format, width, height);
                    gl.framebuffer_renderbuffer(
                        glow::FRAMEBUFFER,
                        attachment,
                        glow::RENDERBUFFER,
                        Some(buffer),
                    );
                }
                if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                    return Err("incomplete framebuffer".into());
                }
                self.size = (width, height);
            }
            gl.viewport(0, 0, width, height);
        }
        Ok(())
    }

    /// The picture as gpui wants it: blue first, top row first.
    pub fn read(&self, opaque: bool) -> Result<gpui::RenderImage, String> {
        let (width, height) = self.size;
        let row = width as usize * 4;
        let mut pixels = vec![0; row * height as usize];
        unsafe {
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            self.gl.read_pixels(
                0,
                0,
                width,
                height,
                glow::BGRA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut pixels)),
            );
        }
        let (top, bottom) = pixels.split_at_mut(row * (height as usize / 2));
        for (a, b) in top
            .chunks_exact_mut(row)
            .zip(bottom.chunks_exact_mut(row).rev())
        {
            a.swap_with_slice(b);
        }
        if opaque {
            pixels
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|pixel| pixel[3] = 255);
        }
        let image =
            image::RgbaImage::from_raw(width as u32, height as u32, pixels).ok_or("no pixels")?;
        Ok(gpui::RenderImage::new(vec![image::Frame::new(image)]))
    }
}

/// Compiles a program. The sources are WebGL 2; desktop OpenGL wants its own version line.
/// Browsers on Windows run shaders with Direct3D. These give the cases GLSL leaves open the same
/// result: whole powers of negative numbers, and limits in the wrong order.
const LIKE_DIRECT3D: &str = "
float d3d_pow(float x, float y) {
  if (x < 0.0 && fract(y) == 0.0) return mod(y, 2.0) == 0.0 ? pow(-x, y) : -pow(-x, y);
  return pow(x, y);
}
vec3 d3d_pow(vec3 x, vec3 y) { return vec3(d3d_pow(x.x, y.x), d3d_pow(x.y, y.y), d3d_pow(x.z, y.z)); }
#define pow d3d_pow
#define clamp(x, low, high) min(max(x, low), high)
#line 1
";

pub fn program(gl: &glow::Context, vertex: &str, fragment: &str) -> Result<glow::Program, String> {
    unsafe {
        let program = gl.create_program()?;
        let mut shaders = Vec::new();
        for (kind, source) in [
            (glow::VERTEX_SHADER, vertex),
            (glow::FRAGMENT_SHADER, fragment),
        ] {
            let shader = gl.create_shader(kind)?;
            let source = source.trim_start().trim_start_matches("#version 300 es");
            gl.shader_source(
                shader,
                &format!("#version 330 core\n{LIKE_DIRECT3D}{source}"),
            );
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(gl.get_shader_info_log(shader));
            }
            gl.attach_shader(program, shader);
            shaders.push(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        for shader in shaders {
            gl.detach_shader(program, shader);
            gl.delete_shader(shader);
        }
        Ok(program)
    }
}
