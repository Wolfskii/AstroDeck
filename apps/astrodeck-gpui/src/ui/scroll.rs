//! Lists with a visible scrollbar, drawn like the web view draws it.
use super::{pointer::*, rem};
use crate::Home;
use gpui::{
    canvas, div, fill, point, prelude::*, px, rgb, size, AnyElement, Bounds, Context, Corners,
    Hsla, PathBuilder, ScrollHandle, Stateful,
};

const WIDTH: f32 = 15.0;
/// Room for the arrow at each end.
const ARROW: f32 = 18.0;

#[derive(Clone, Copy)]
pub struct Bar {
    pub thumb: Hsla,
    pub track: Hsla,
}

impl Bar {
    pub fn dark() -> Self {
        Self {
            thumb: rgb(0x77808d).into(),
            track: rgb(0x242424).into(),
        }
    }
}

struct Thumb {
    top: f32,
    height: f32,
    travel: f32,
    limit: f32,
}

fn thumb(handle: &ScrollHandle, height: f32) -> Thumb {
    let limit = f32::from(handle.max_offset().height);
    let page = f32::from(handle.bounds().size.height).max(1.0);
    let rail = (height - ARROW * 2.0).max(1.0);
    let length = (rail * page / (page + limit)).max(rem(1.0)).min(rail);
    let travel = rail - length;
    let at = (-f32::from(handle.offset().y) / limit.max(1.0)).clamp(0.0, 1.0);
    Thumb {
        top: ARROW + travel * at,
        height: length,
        travel,
        limit,
    }
}

/// Whether the content was taller than its box in the last frame.
pub fn overflows(handle: &ScrollHandle) -> bool {
    handle.max_offset().height > px(0.5)
}

/// Pixels left until the end of the list.
pub fn remaining(handle: &ScrollHandle) -> f32 {
    f32::from(handle.max_offset().height + handle.offset().y)
}

/// `content` in a box that scrolls and takes 15 px for the scrollbar when it is needed.
/// The caller gives the outer box its size.
pub fn scroller(
    id: &'static str,
    handle: &ScrollHandle,
    bar: Bar,
    content: Stateful<gpui::Div>,
    cx: &mut Context<Home>,
) -> gpui::Div {
    div()
        .flex()
        .min_h_0()
        .min_w_0()
        .child(
            content
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(handle),
        )
        .when(overflows(handle), |view| {
            view.child(scrollbar(id, handle, bar, cx))
        })
}

pub fn scrollbar(
    id: &'static str,
    handle: &ScrollHandle,
    bar: Bar,
    cx: &mut Context<Home>,
) -> AnyElement {
    let (paint_handle, drag_handle) = (handle.clone(), handle.clone());
    div()
        .relative()
        .flex_none()
        .w(px(WIDTH))
        .h_full()
        .bg(bar.track)
        .occlude()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let shape = thumb(&paint_handle, bounds.size.height.into());
                    let area = Bounds::new(
                        bounds.origin + point(px(3.), px(shape.top)),
                        size(px(9.), px(shape.height)),
                    );
                    window.paint_quad(fill(area, bar.thumb).corner_radii(Corners::all(px(4.5))));
                    let middle = bounds.left() + px(WIDTH / 2.0);
                    for (base, tip) in [
                        (bounds.top() + px(11.5), bounds.top() + px(5.5)),
                        (bounds.bottom() - px(11.5), bounds.bottom() - px(5.5)),
                    ] {
                        let mut path = PathBuilder::fill();
                        path.move_to(point(middle - px(4.5), base));
                        path.line_to(point(middle, tip));
                        path.line_to(point(middle + px(4.5), base));
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, bar.thumb);
                        }
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(pointer_area(cx, move |home, pointer, _, cx| {
            let height = f32::from(pointer.bounds.size.height);
            let at = f32::from(pointer.at.y - pointer.bounds.top());
            let shape = thumb(&drag_handle, height);
            let scroll_to = |offset: f32| {
                let offset = offset.clamp(0.0, shape.limit);
                drag_handle.set_offset(point(drag_handle.offset().x, px(-offset)));
            };
            let now = -f32::from(drag_handle.offset().y);
            match pointer.phase {
                Phase::Down if pointer.inside => {
                    if at < ARROW {
                        scroll_to(now - 40.0);
                    } else if at > height - ARROW {
                        scroll_to(now + 40.0);
                    } else if at < shape.top || at > shape.top + shape.height {
                        let page = f32::from(drag_handle.bounds().size.height) * 0.875;
                        scroll_to(if at < shape.top {
                            now - page
                        } else {
                            now + page
                        });
                    } else {
                        home.ui.scroll_drag = Some((id, at - shape.top));
                    }
                    cx.notify();
                }
                Phase::Move => {
                    if let Some((_, grab)) = home.ui.scroll_drag.filter(|drag| drag.0 == id) {
                        if shape.travel > 0.0 {
                            scroll_to((at - grab - ARROW) / shape.travel * shape.limit);
                            cx.notify();
                        }
                    }
                }
                Phase::Up if home.ui.scroll_drag.is_some_and(|drag| drag.0 == id) => {
                    home.ui.scroll_drag = None;
                }
                _ => {}
            }
        }))
        .into_any_element()
}
