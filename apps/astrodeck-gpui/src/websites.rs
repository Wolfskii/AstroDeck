//! The user's own websites. Each is a web view on top of the window, right of the side navigation.
//! They stay loaded for a while after leaving them, so coming back does not load them again.
use crate::settings::normalize_custom_url;
use crate::ui::{kit::View, NAV_WIDTH};
#[cfg(windows)]
use crate::window_ops;
use crate::{Home, Page};
use gpui::{Context, Window};
use std::time::{Duration, Instant};

const IDLE_LIMIT: Duration = Duration::from_secs(5 * 60);

struct Kept {
    id: String,
    url: String,
    view: wry::WebView,
    shown: bool,
    /// Since when it is no longer on screen.
    left: Option<Instant>,
    /// The parts that notifications are in front of, in pixels.
    #[cfg(windows)]
    holes: Vec<[i32; 4]>,
}

#[derive(Default)]
pub struct Websites {
    kept: Vec<Kept>,
    context: Option<wry::WebContext>,
    /// The website a web view is being made for.
    opening: Option<String>,
    /// The website that could not be opened. It is tried again when the user comes back to it.
    failed: Option<String>,
    pub error: String,
}

/// The window a web view goes into.
struct Parent(raw_window_handle::RawWindowHandle);

impl raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        // The app has one window, which lives as long as the app.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(self.0) })
    }
}

impl Websites {
    pub fn any(&self) -> bool {
        !self.kept.is_empty()
    }

    pub fn on_screen(&self) -> bool {
        self.kept.iter().any(|kept| kept.shown)
    }
}

fn expired(left: Option<Instant>, now: Instant) -> bool {
    left.is_some_and(|left| now.duration_since(left) >= IDLE_LIMIT)
}

impl Home {
    /// Shows the website of the page that is open and hides or closes the others.
    pub fn sync_websites(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.live {
            return;
        }
        let now = Instant::now();
        let wanted = match self.page {
            Page::CustomView(index) => self.preferences.custom_views.get(index).cloned(),
            _ => None,
        };
        let views = &self.preferences.custom_views;
        self.websites
            .kept
            .retain(|kept| !expired(kept.left, now) && views.iter().any(|view| view.id == kept.id));

        let shown = wanted.as_ref().map(|view| view.id.clone());
        if self.websites.failed != shown {
            self.websites.failed = None;
            self.websites.error.clear();
        }
        if let Some(view) = wanted.filter(|_| self.websites.failed.is_none()) {
            let opened = normalize_custom_url(&view.url)
                .and_then(|url| self.open_website(view.id.clone(), url, window, cx));
            if let Err(error) = opened {
                self.websites.failed = Some(view.id);
                self.websites.error = error;
            }
        }
        // A web view covers everything the app draws, so it steps aside for the update question.
        let covered = self.update_asked();
        let size = window.viewport_size();
        let notice = self.ui.notices.area(View::of(window));
        #[cfg(windows)]
        let (holes, corner) = {
            let pixels = |side: f32| (side * window.scale_factor()).round() as i32;
            let holes = notice
                .iter()
                .map(|[x, y, w, h]| [x - NAV_WIDTH, *y, *w, *h].map(pixels));
            (
                holes.collect::<Vec<_>>(),
                pixels(crate::ui::notices::RADIUS),
            )
        };
        // Elsewhere the website is in front of everything, so it makes room.
        let lowest = notice.map_or(0.0, |[_, top, _, height]| top + height + 18.0);
        let top = if cfg!(windows) { 0.0 } else { lowest };
        for kept in &mut self.websites.kept {
            let active = shown.as_ref() == Some(&kept.id);
            kept.left = if active {
                None
            } else {
                kept.left.or(Some(now))
            };
            let show = active && !covered;
            if show {
                let _ = kept.view.set_bounds(bounds(size, top));
                #[cfg(windows)]
                if kept.holes != holes {
                    window_ops::open_holes(&kept.view, &holes, corner);
                    kept.holes.clone_from(&holes);
                }
            }
            if show != kept.shown {
                kept.shown = show;
                let _ = kept.view.set_visible(show);
                if !show {
                    let _ = kept.view.focus_parent();
                }
            }
        }
        #[cfg(target_os = "linux")]
        if self.websites.any() {
            let _ = gtk::main_iteration_do(false);
        }
    }
}

fn bounds(size: gpui::Size<gpui::Pixels>, top: f32) -> wry::Rect {
    wry::Rect {
        position: wry::dpi::LogicalPosition::new(f64::from(NAV_WIDTH), f64::from(top)).into(),
        size: wry::dpi::LogicalSize::new(
            (f64::from(f32::from(size.width)) - f64::from(NAV_WIDTH)).max(1.0),
            f64::from(f32::from(size.height) - top).max(1.0),
        )
        .into(),
    }
}

fn failure(error: wry::Error) -> String {
    format!("Could not open website: {error}")
}

impl Home {
    fn open_website(
        &mut self,
        id: String,
        url: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let websites = &mut self.websites;
        if let Some(kept) = websites.kept.iter_mut().find(|kept| kept.id == id) {
            if kept.url != url {
                kept.view.load_url(&url).map_err(failure)?;
                kept.url = url;
            }
            return Ok(());
        }
        if websites.opening.is_some() {
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        let parent = {
            let parent = crate::x11_webview_parent(window)
                .ok_or("Embedded websites on Linux currently require an X11 session.")?;
            if !gtk::is_initialized_main_thread() {
                gtk::init().map_err(|error| format!("Could not initialize WebKitGTK: {error}"))?;
            }
            let handle = raw_window_handle::HasWindowHandle::window_handle(&parent);
            Parent(handle.map_err(|error| error.to_string())?.as_raw())
        };
        #[cfg(not(target_os = "linux"))]
        let parent = {
            let handle = raw_window_handle::HasWindowHandle::window_handle(window);
            Parent(handle.map_err(|error| error.to_string())?.as_raw())
        };
        // Sign-ins and other site data stay in the app's own folder.
        let mut context = websites.context.take().unwrap_or_else(|| {
            wry::WebContext::new(
                dirs::data_local_dir().map(|base| base.join("com.astrodeck.app").join("websites")),
            )
        });
        websites.opening = Some(id.clone());
        let size = window.viewport_size();
        // Making a web view handles window messages while it waits, and those may need the app.
        // So it happens in a task, where nothing holds on to the app.
        cx.spawn(async move |home, cx| {
            let made = wry::WebViewBuilder::new_with_web_context(&mut context)
                .with_url(&url)
                .with_clipboard(true)
                .with_bounds(bounds(size, 0.0))
                .build_as_child(&parent);
            let _ = home.update(cx, |home, cx| {
                let websites = &mut home.websites;
                websites.opening = None;
                websites.context = Some(context);
                match made {
                    Ok(view) => {
                        websites.kept.push(Kept {
                            id,
                            url,
                            view,
                            shown: true,
                            left: None,
                            #[cfg(windows)]
                            holes: Vec::new(),
                        });
                    }
                    Err(error) => {
                        websites.failed = Some(id);
                        websites.error = failure(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn websites_close_five_minutes_after_leaving() {
        let left = Instant::now();
        assert!(!expired(None, left));
        assert!(!expired(Some(left), left + Duration::from_secs(299)));
        assert!(expired(Some(left), left + Duration::from_secs(300)));
    }
}
