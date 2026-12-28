//! Raw pointer handling for sliders and dragging, where gpui's click helpers are not enough.
use crate::Home;
use gpui::{
    canvas, prelude::*, Bounds, Context, DispatchPhase, HitboxBehavior, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Down,
    Move,
    Up,
}

#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub phase: Phase,
    pub at: Point<Pixels>,
    pub bounds: Bounds<Pixels>,
    /// The pointer is over this area and nothing covers it.
    pub inside: bool,
}

impl Pointer {
    /// Position across the area, 0 to 1 from the left.
    pub fn across(&self) -> f32 {
        ((self.at.x - self.bounds.left()) / self.bounds.size.width).clamp(0.0, 1.0)
    }
    /// Position down the area, 0 to 1 from the top.
    pub fn down(&self) -> f32 {
        ((self.at.y - self.bounds.top()) / self.bounds.size.height).clamp(0.0, 1.0)
    }
}

/// An invisible layer over its parent. Every press, move and release is reported, also those
/// outside the area, so a drag can go on past the edges; the handler keeps the drag state.
pub fn pointer_area(
    cx: &Context<Home>,
    handler: impl Fn(&mut Home, Pointer, &mut Window, &mut Context<Home>) + 'static,
) -> impl IntoElement {
    let home = cx.weak_entity();
    let handler = std::rc::Rc::new(handler);
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            macro_rules! listen {
                ($event:ty, $phase:expr, $when:expr) => {{
                    let (home, handler, hitbox) = (home.clone(), handler.clone(), hitbox.clone());
                    window.on_mouse_event(move |event: &$event, phase, window, cx| {
                        let when: fn(&$event) -> bool = $when;
                        if phase != DispatchPhase::Bubble || !when(event) {
                            return;
                        }
                        let pointer = Pointer {
                            phase: $phase,
                            at: event.position,
                            bounds,
                            inside: hitbox.is_hovered(window),
                        };
                        let _ = home.update(cx, |home, cx| handler(home, pointer, window, cx));
                    });
                }};
            }
            listen!(MouseDownEvent, Phase::Down, |event| event.button
                == MouseButton::Left);
            listen!(MouseMoveEvent, Phase::Move, |_| true);
            listen!(MouseUpEvent, Phase::Up, |event| event.button
                == MouseButton::Left);
        },
    )
    .absolute()
    .inset_0()
}
