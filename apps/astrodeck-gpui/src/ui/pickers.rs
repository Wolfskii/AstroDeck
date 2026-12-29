//! Color pickers: a field for saturation and brightness, a hue bar and a hex value.
use super::{kit::*, pointer::*, settings::Look, text::*};
use crate::{
    color_hsv, hsv_color,
    settings::Change,
    text_input::{InputEvent, TextInput},
    Home,
};
use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, relative, rgb, Context, Div, Entity,
    Stateful, Window,
};

const PANEL: u32 = 0x12141a;
const PRESETS: [u32; 5] = [0xf3d37a, 0xf5f5f7, 0x7eb6ff, 0x5ee0a0, 0xff8a6a];

/// The setting a picker changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Digit,
    Border,
    Background,
    Overlay,
    Website,
}

const TARGETS: [Target; 5] = [
    Target::Digit,
    Target::Border,
    Target::Background,
    Target::Overlay,
    Target::Website,
];

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Plane,
    Hue,
}

struct Picker {
    /// Hue, saturation and brightness. Kept because gray and black have no hue of their own.
    hsv: (f32, f32, f32),
    draft: Entity<TextInput>,
    typing: bool,
}

pub struct Pickers {
    each: Vec<Picker>,
    drag: Option<(Target, Part)>,
    pub overlay_open: bool,
    pub website_open: bool,
}

impl Pickers {
    pub fn new(cx: &mut Context<Home>) -> Self {
        let each = TARGETS.map(|target| {
            let draft = cx.new(|cx| {
                let mut input = TextInput::new("", cx);
                input.max_chars = Some(7);
                input.spacing = 0.06;
                input
            });
            cx.subscribe(&draft, move |home: &mut Home, _, event, cx| {
                if matches!(event, InputEvent::Submitted) {
                    home.commit_draft(target, cx);
                }
                cx.notify();
            })
            .detach();
            Picker {
                hsv: (0., 0., 0.),
                draft,
                typing: false,
            }
        });
        Self {
            each: each.into(),
            drag: None,
            overlay_open: false,
            website_open: false,
        }
    }
}

fn written(color: u32) -> String {
    format!("#{color:06x}")
}

/// A line of `width` px around an element, `gap` px away from it.
fn halo(gap: f32, width: f32, radius: f32, color: gpui::Hsla) -> Div {
    let out = px(-gap - width);
    div()
        .absolute()
        .top(out)
        .right(out)
        .bottom(out)
        .left(out)
        .rounded(px(radius + gap + width))
        .border(px(width))
        .border_color(color)
}

fn inner_line(radius: f32, color: gpui::Hsla) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .border_1()
        .border_color(color)
}

/// The parts in which the pickers of the clock and of the control bar differ.
struct Shape {
    plane: f32,
    radius: f32,
    hue: f32,
    line: gpui::Hsla,
    dot: [gpui::Hsla; 2],
    dot_fall: (f32, f32),
    thumb: (f32, u32),
    thumb_shadow: gpui::BoxShadow,
}

fn clock_shape() -> Shape {
    Shape {
        plane: 168.,
        radius: 14.,
        hue: 16.,
        line: white(0.08),
        dot: [black(0.55), black(0.35)],
        dot_fall: (6., 16.),
        thumb: (3., PANEL),
        thumb_shadow: shadow(2., 10., black(0.45)),
    }
}

fn bar_shape() -> Shape {
    let ink = |opacity| alpha(0x111827, opacity);
    Shape {
        plane: 132.,
        radius: 12.,
        hue: 18.,
        line: ink(0.12),
        dot: [ink(0.45), ink(0.28)],
        dot_fall: (2., 8.),
        thumb: (2., 0x111827),
        thumb_shadow: shadow(2., 8., ink(0.22)),
    }
}

impl Home {
    fn picker_color(&self, target: Target) -> u32 {
        let preferences = &self.preferences;
        match target {
            Target::Digit => hex(&preferences.clock_digit_color, 0xf3d37a),
            Target::Border => hex(&preferences.clock_digit_border_color, 0x111111),
            Target::Background => hex(&preferences.clock_bg_color, 0x3b82f6),
            Target::Overlay => hex(&preferences.controls_overlay_color, 0),
            Target::Website => self.ui.settings.apps.color,
        }
    }

    /// Shows a color everywhere without saving it yet.
    fn preview_color(&mut self, target: Target, color: u32) {
        let preferences = &mut self.preferences;
        match target {
            Target::Digit => preferences.clock_digit_color = written(color),
            Target::Border => preferences.clock_digit_border_color = written(color),
            Target::Background => preferences.clock_bg_color = written(color),
            Target::Overlay => preferences.controls_overlay_color = written(color),
            Target::Website => self.ui.settings.apps.color = color,
        }
    }

    fn save_color(&mut self, target: Target, cx: &mut Context<Self>) {
        let color = written(self.picker_color(target));
        self.save_setting(
            match target {
                Target::Digit => Change::ClockColor(color),
                Target::Border => Change::ClockBorderColor(color),
                Target::Background => Change::ClockBackgroundColor(color),
                Target::Overlay => Change::ControlsOverlayColor(color),
                Target::Website => return,
            },
            cx,
        );
    }

    fn pick(&mut self, target: Target, hsv: (f32, f32, f32), cx: &mut Context<Self>) {
        let color = hsv_color(hsv.0, hsv.1, hsv.2);
        let picker = &mut self.ui.settings.pickers.each[target as usize];
        picker.hsv = hsv;
        picker.draft.update(cx, |input, cx| {
            input.set_text(&written(color).to_uppercase(), cx)
        });
        self.preview_color(target, color);
        cx.notify();
    }

    fn commit_draft(&mut self, target: Target, cx: &mut Context<Self>) {
        let text = self.ui.settings.pickers.each[target as usize]
            .draft
            .read(cx)
            .text();
        let digits = text.trim().trim_start_matches('#');
        let color = (digits.len() == 6)
            .then(|| u32::from_str_radix(digits, 16).ok())
            .flatten();
        self.pick(
            target,
            color_hsv(color.unwrap_or_else(|| self.picker_color(target))),
            cx,
        );
        if color.is_some() {
            self.save_color(target, cx);
        }
    }

    /// Follows changes made elsewhere and takes over what was typed once the field is left.
    fn sync_picker(&mut self, target: Target, window: &Window, cx: &mut Context<Self>) {
        let color = self.picker_color(target);
        let picker = &mut self.ui.settings.pickers.each[target as usize];
        let (focused, text) = {
            let draft = picker.draft.read(cx);
            (draft.is_focused(window), draft.text())
        };
        let left = std::mem::replace(&mut picker.typing, focused) && !focused;
        let changed = hsv_color(picker.hsv.0, picker.hsv.1, picker.hsv.2) != color;
        if changed {
            picker.hsv = color_hsv(color);
        }
        let shown = written(color).to_uppercase();
        if left && text != shown {
            self.commit_draft(target, cx);
        } else if text != shown && (changed || !focused) {
            picker
                .draft
                .update(cx, |input, cx| input.set_text(&shown, cx));
        }
    }

    fn drag_area(&self, target: Target, part: Part, cx: &mut Context<Self>) -> impl IntoElement {
        pointer_area(cx, move |home, pointer, _, cx| {
            let pickers = &mut home.ui.settings.pickers;
            let held = pickers.drag == Some((target, part));
            match pointer.phase {
                Phase::Down if pointer.inside => pickers.drag = Some((target, part)),
                Phase::Move if held => {}
                Phase::Up if held => {
                    pickers.drag = None;
                    if target == Target::Overlay {
                        pickers.overlay_open = false;
                    }
                    home.save_color(target, cx);
                    cx.notify();
                    return;
                }
                _ => return,
            }
            let (hue, saturation, brightness) = home.ui.settings.pickers.each[target as usize].hsv;
            let next = match part {
                Part::Plane => (hue, pointer.across(), 1. - pointer.down()),
                Part::Hue => (pointer.across() * 360., saturation, brightness),
            };
            home.pick(target, next, cx);
        })
    }

    fn plane(&self, target: Target, shape: Shape, cx: &mut Context<Self>) -> Div {
        let (hue, saturation, brightness) = self.ui.settings.pickers.each[target as usize].hsv;
        let layer = |angle: f32, from: gpui::Hsla, to: gpui::Hsla| {
            div()
                .absolute()
                .inset_0()
                .rounded(px(shape.radius))
                .bg(linear_gradient(
                    angle,
                    linear_color_stop(from, 0.),
                    linear_color_stop(to, 1.),
                ))
        };
        div()
            .relative()
            .flex_none()
            .h(px(shape.plane))
            .cursor_crosshair()
            .child(layer(90., white(1.), rgb(hsv_color(hue, 1., 1.)).into()))
            .child(layer(0., black(1.), black(0.)))
            .child(inner_line(shape.radius, shape.line))
            .child(
                div()
                    .absolute()
                    .left(relative(saturation))
                    .top(relative(1. - brightness))
                    .ml(px(-9.))
                    .mt(px(-9.))
                    .size(px(18.))
                    .rounded_full()
                    .shadow(vec![shadow(
                        shape.dot_fall.0,
                        shape.dot_fall.1,
                        shape.dot[1],
                    )])
                    .border_2()
                    .border_color(rgb(0xffffff))
                    .bg(rgb(hsv_color(hue, saturation, brightness)))
                    .child(halo(2., 1., 9., shape.dot[0])),
            )
            .child(self.drag_area(target, Part::Plane, cx))
    }

    fn hue_bar(&self, target: Target, shape: Shape, cx: &mut Context<Self>) -> Div {
        let hue = self.ui.settings.pickers.each[target as usize].hsv.0;
        const STOPS: [u32; 7] = [
            0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000,
        ];
        let parts = STOPS.windows(2).enumerate().map(|(at, pair)| {
            div()
                .flex_1()
                .h_full()
                .when(at == 0, |part| part.rounded_l(px(shape.hue / 2.)))
                .when(at == 5, |part| part.rounded_r(px(shape.hue / 2.)))
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(rgb(pair[0]), 0.),
                    linear_color_stop(rgb(pair[1]), 1.),
                ))
        });
        div()
            .relative()
            .flex()
            .flex_none()
            .h(px(shape.hue))
            .cursor_pointer()
            .children(parts)
            .child(inner_line(shape.hue / 2., shape.line))
            .child(
                div()
                    .absolute()
                    .left(relative(hue / 360.))
                    .top(px(shape.hue / 2. - 11.))
                    .ml(px(-11.))
                    .size(px(22.))
                    .rounded_full()
                    .border(px(shape.thumb.0))
                    .border_color(rgb(shape.thumb.1))
                    .bg(rgb(0xffffff))
                    .shadow(vec![shape.thumb_shadow]),
            )
            .child(self.drag_area(target, Part::Hue, cx))
    }

    /// The large picker of the Home section.
    pub fn color_picker(
        &mut self,
        target: Target,
        room: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.sync_picker(target, window, cx);
        let color = self.picker_color(target);
        let draft = self.ui.settings.pickers.each[target as usize].draft.clone();
        let presets = PRESETS.map(|preset| {
            div()
                .id(preset as usize)
                .relative()
                .size(px(28.))
                .rounded_full()
                .bg(rgb(preset))
                .cursor_pointer()
                .child(inner_line(
                    14.,
                    white(if color == preset { 0.2 } else { 0.16 }),
                ))
                .when(color == preset, |dot| {
                    dot.child(halo(2., 2., 14., rgb(0xf5f5f7).into()))
                })
                .on_click(cx.listener(move |home, _, _, cx| {
                    home.pick(target, color_hsv(preset), cx);
                    home.save_color(target, cx);
                }))
        });
        let field = super::sheets::field(&draft, cx)
            .flex_1()
            .font_family("Segoe UI")
            .text_size(px(12.48))
            .line_height(px(17.))
            .font_weight(gpui::FontWeight(700.))
            .text_color(rgb(0xf5f5f7));
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .w(px(room.min(420.)))
            .mt(px(14.))
            .p(px(16.))
            .rounded(px(18.))
            .border_1()
            .border_color(white(0.08))
            .bg(rgb(PANEL))
            .child(self.plane(target, clock_shape(), cx))
            .child(self.hue_bar(target, clock_shape(), cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .size(px(42.))
                            .rounded(px(12.))
                            .bg(rgb(color))
                            .child(inner_line(12., white(0.16))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .gap(px(10.))
                            .min_w_0()
                            .h(px(42.))
                            .px(px(12.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(white(0.1))
                            .bg(rgb(0x0c0e13))
                            .child(
                                flat("HEX")
                                    .size(12.48)
                                    .weight(700.)
                                    .spacing(0.08)
                                    .color(alpha(0xf5f5f7, 0.55)),
                            )
                            .child(field),
                    ),
            )
            .child(div().flex().gap(px(10.)).children(presets))
    }

    /// The picker of the control bar: a swatch that opens the color field.
    pub fn spectrum_picker(&mut self, look: Look, enabled: bool, cx: &mut Context<Self>) -> Div {
        let color = self.picker_color(Target::Overlay);
        let picker = &mut self.ui.settings.pickers.each[Target::Overlay as usize];
        if hsv_color(picker.hsv.0, picker.hsv.1, picker.hsv.2) != color {
            picker.hsv = color_hsv(color);
        }
        let open = self.ui.settings.pickers.overlay_open && enabled;
        let swatch: Stateful<Div> = div()
            .id("overlay-swatch")
            .relative()
            .flex_none()
            .size(px(36.))
            .rounded(px(10.))
            .bg(rgb(color))
            .border_1()
            .border_color(alpha(0x111827, 0.16))
            .child(inner_line(9., white(0.35)))
            .when(open, |swatch| {
                swatch.child(halo(1., 2., 9., rgb(look.blue).into()))
            })
            .when(enabled, |swatch| {
                swatch
                    .cursor_pointer()
                    .on_click(cx.listener(|home, _, _, cx| {
                        home.ui.settings.pickers.overlay_open ^= true;
                        cx.notify();
                    }))
            });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(swatch)
                    .child(
                        flat(written(color).to_uppercase())
                            .size(14.72)
                            .weight(650.)
                            .spacing(0.04)
                            .color(rgb(look.ink)),
                    ),
            )
            .when(open, |view| {
                view.child(self.plane(Target::Overlay, bar_shape(), cx))
                    .child(self.hue_bar(Target::Overlay, bar_shape(), cx))
            })
    }

    /// The color of a website: the browser has its own dialog for this, here it opens in place.
    pub fn website_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.color_picker(Target::Website, 420., window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_way_through_hue_and_saturation() {
        for color in PRESETS
            .into_iter()
            .chain([0, 0xffffff, 0x3b82f6, 0x7b2d8e, 0x111111])
        {
            let (hue, saturation, brightness) = color_hsv(color);
            assert_eq!(
                hsv_color(hue, saturation, brightness),
                color,
                "{}",
                written(color)
            );
        }
    }
}
