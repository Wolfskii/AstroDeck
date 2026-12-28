//! Notifications that slide in from the top, in front of every page, one at a time. A click opens
//! the app they are about.
use super::{glyphs, kit::*, text::*};
use crate::Home;
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, SharedString, Window};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const HEIGHT: f32 = 84.0;
const WIDTH: f32 = 460.0;
const TOP: f32 = 18.0;
pub const RADIUS: f32 = 24.0;
const WAITING: usize = 20;
/// Old news is not worth showing when the window opens much later.
const FRESH: Duration = Duration::from_secs(60 * 60);
const SLIDE: Duration = Duration::from_millis(420);
const LEAVE: Duration = Duration::from_millis(220);

pub struct Notice {
    /// The app that opens with a click, as in the side menu.
    pub app: String,
    pub mark: &'static str,
    pub color: u32,
    pub title: String,
    pub text: String,
    pub lasts: Duration,
}

struct Shown {
    id: usize,
    notice: Notice,
    left: Duration,
    /// 0 above the window, 1 in place.
    slide: Transition,
    leaving: bool,
}

pub struct NoticeState {
    shown: Option<Shown>,
    /// Each comes in once the one before it is gone.
    waiting: VecDeque<(Instant, Notice)>,
    /// Nothing goes away while the pointer is on it.
    hover: bool,
    stepped: Instant,
    count: usize,
}

impl NoticeState {
    pub fn new() -> Self {
        Self {
            shown: None,
            waiting: VecDeque::new(),
            hover: false,
            stepped: Instant::now(),
            count: 0,
        }
    }

    pub fn add(&mut self, notice: Notice) {
        // The same news again only shows once.
        self.waiting
            .retain(|(_, known)| known.title != notice.title || known.text != notice.text);
        self.waiting.push_back((Instant::now(), notice));
        if self.waiting.len() > WAITING {
            self.waiting.pop_front();
        }
    }

    fn close(&mut self, id: usize) {
        if let Some(shown) = self
            .shown
            .as_mut()
            .filter(|shown| shown.id == id && !shown.leaving)
        {
            shown.leaving = true;
            self.hover = false;
            shown.slide.set(0.0, LEAVE);
        }
    }

    fn step(&mut self, passed: Duration) {
        self.waiting.retain(|(at, _)| at.elapsed() < FRESH);
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.leaving && !shown.slide.active())
        {
            self.shown = None;
        }
        if let Some(shown) = self.shown.as_mut().filter(|_| !self.hover) {
            shown.left = shown.left.saturating_sub(passed);
            if shown.left.is_zero() {
                let id = shown.id;
                self.close(id);
            }
        }
        if self.shown.is_none() {
            self.hover = false;
            let Some((_, notice)) = self.waiting.pop_front() else {
                return;
            };
            let mut slide = Transition::new(0.0).curve([0.2, 1.25, 0.35, 1.0]);
            slide.set(1.0, SLIDE);
            self.count += 1;
            self.shown = Some(Shown {
                id: self.count,
                left: notice.lasts,
                notice,
                slide,
                leaving: false,
            });
        }
    }

    fn moving(&self) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| shown.slide.active())
    }

    /// The left, top, width and height of a notification that stands still.
    pub fn area(&self, view: View) -> Option<[f32; 4]> {
        let still = self
            .shown
            .as_ref()
            .is_some_and(|shown| !shown.leaving && !shown.slide.active());
        still.then(|| [left(view), TOP, width(view), HEIGHT])
    }
}

fn width(view: View) -> f32 {
    WIDTH.min(view.w - 32.0)
}

fn left(view: View) -> f32 {
    ((view.w - width(view)) / 2.0).round()
}

impl Home {
    /// Tells the user something, whatever page is open.
    pub fn notify(&mut self, notice: Notice, cx: &mut Context<Self>) {
        self.log(
            "Notifications",
            format!("{}: {}", notice.title, notice.text),
        );
        self.ui.notices.add(notice);
        cx.notify();
    }

    pub fn notices_view(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = &mut self.ui.notices;
        let now = Instant::now();
        let passed = now - std::mem::replace(&mut state.stepped, now);
        // The time in the tray does not count.
        if self.shown {
            state.step(passed.min(Duration::from_secs(1)));
        }
        if state.moving() {
            window.request_animation_frame();
        }
        let card = self.notice_card(self.ui.notices.shown.as_ref()?, view, cx);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(card)
                .into_any_element(),
        )
    }

    fn notice_card(&self, shown: &Shown, view: View, cx: &mut Context<Self>) -> AnyElement {
        let Shown { id, notice, .. } = shown;
        let id = *id;
        let slide = shown.slide.value();
        let top = TOP
            - (1.0 - slide)
                * if shown.leaving {
                    24.0
                } else {
                    TOP + HEIGHT + 30.0
                };
        let app = notice.app.clone();
        let close = div()
            .id(("close-notice", id))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(44.))
            .rounded_full()
            .text_color(white(0.5))
            .hover(|style| style.bg(white(0.1)).text_color(white(0.95)))
            .on_click(cx.listener(move |home, _, _, cx| {
                cx.stop_propagation();
                home.ui.notices.close(id);
                cx.notify();
            }))
            .child(icon(glyphs::CLOSE, 18.));
        let tile = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(50.))
            .rounded(px(15.))
            .bg(alpha(notice.color, 0.15))
            .child(icon(notice.mark, 28.).color(rgb(notice.color)));
        let words = div()
            .flex_1()
            .min_w_0()
            .child(
                txt(notice.title.clone())
                    .size(17.)
                    .weight(650.)
                    .color(rgb(0xf7f8fb)),
            )
            .child(
                div()
                    .mt(px(3.))
                    .child(txt(notice.text.clone()).size(14.4).color(white(0.66))),
            );
        div()
            .id(SharedString::from(format!("notice-{id}")))
            .absolute()
            .left(px(left(view)))
            .top(px(top))
            .w(px(width(view)))
            .h(px(HEIGHT))
            .occlude()
            .flex()
            .items_center()
            .gap(px(15.))
            .pl(px(17.))
            .pr(px(12.))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(white(0.12))
            .bg(rgb(0x16181f))
            .shadow(vec![
                shadow(14., 38., black(0.42)),
                shadow(2., 6., black(0.28)),
            ])
            .opacity(slide.clamp(0.0, 1.0))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(0x1d2029)))
            .on_hover(cx.listener(|home, inside: &bool, _, cx| {
                home.ui.notices.hover = *inside;
                cx.notify();
            }))
            .when(!shown.leaving, |card| {
                card.on_click(cx.listener(move |home, _, _, cx| {
                    home.ui.notices.close(id);
                    home.open_app(&app, cx);
                }))
            })
            .child(tile)
            .child(words)
            .child(close)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(title: &str) -> Notice {
        let lasts = Duration::from_secs(5);
        Notice {
            app: "aiStatus".into(),
            mark: "",
            color: 0,
            title: title.into(),
            text: String::new(),
            lasts,
        }
    }

    fn title(state: &NoticeState) -> Option<&str> {
        state
            .shown
            .as_ref()
            .filter(|shown| !shown.leaving)
            .map(|shown| shown.notice.title.as_str())
    }

    /// As when a movement is over.
    fn settle(state: &mut NoticeState) {
        let shown = state.shown.as_mut().unwrap();
        shown.slide = Transition::new(shown.slide.target());
    }

    #[test]
    fn the_next_one_waits_until_the_one_before_it_is_gone() {
        let mut state = NoticeState::new();
        ["a", "b", "b", "c"]
            .iter()
            .for_each(|title| state.add(notice(title)));
        for (title_now, waiting) in [("a", 2), ("b", 1), ("c", 0)] {
            state.step(Duration::ZERO);
            assert_eq!(
                (title(&state), state.waiting.len()),
                (Some(title_now), waiting)
            );
            state.step(Duration::from_secs(4));
            assert_eq!(title(&state), Some(title_now));
            state.step(Duration::from_secs(1));
            // Still on its way out.
            state.step(Duration::from_secs(1));
            assert_eq!((title(&state), state.waiting.len()), (None, waiting));
            settle(&mut state);
        }
        state.step(Duration::ZERO);
        assert!(state.shown.is_none());
    }

    #[test]
    fn they_leave_after_a_while_but_not_under_the_pointer() {
        let mut state = NoticeState::new();
        state.add(notice("a"));
        state.step(Duration::ZERO);
        state.hover = true;
        state.step(Duration::from_secs(20));
        assert_eq!(title(&state), Some("a"));
        state.hover = false;
        state.step(Duration::from_secs(4));
        assert_eq!(title(&state), Some("a"));
        state.step(Duration::from_secs(1));
        assert_eq!(title(&state), None);
    }

    #[test]
    fn only_a_card_that_stands_still_has_an_area() {
        let mut state = NoticeState::new();
        state.add(notice("a"));
        state.step(Duration::ZERO);
        let (wide, narrow) = (
            View {
                w: 1000.0,
                h: 600.0,
            },
            View { w: 400.0, h: 600.0 },
        );
        assert_eq!(state.area(wide), None);
        settle(&mut state);
        assert_eq!(state.area(wide), Some([270.0, 18.0, 460.0, 84.0]));
        assert_eq!(state.area(narrow), Some([16.0, 18.0, 368.0, 84.0]));
        state.close(1);
        assert_eq!(state.area(wide), None);
    }
}
