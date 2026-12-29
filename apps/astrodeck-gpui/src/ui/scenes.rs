//! Teams, VS Code and the button grid of installed plugins.
use super::{centered_note, glyphs, kit::*, text::*, SIDE_INSET};
use crate::Home;
use gpui::{
    div, prelude::*, px, rgb, AnyElement, Context, Div, MouseButton, RenderImage, SharedString,
    Stateful,
};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const GLYPH: u32 = 0x2d2c35;
const GLYPH_HOVER: u32 = 0x3a3944;

/// What only these views know.
#[derive(Default)]
pub struct SceneState {
    /// Without a connection to Teams the buttons follow their own clicks.
    muted: bool,
    camera_off: bool,
    /// The button that is held down or was just clicked, and when it springs back.
    pressed: Option<(String, Option<Instant>)>,
}

fn emoji(action: &str) -> Option<&'static Arc<RenderImage>> {
    static IMAGES: OnceLock<Vec<(&str, Arc<RenderImage>)>> = OnceLock::new();
    macro_rules! load {
        ($($action:literal $file:literal)*) => {
            [$(($action, &include_bytes!(concat!("../../assets/teams/", $file, ".png"))[..])),*]
        };
    }
    let images = IMAGES.get_or_init(|| {
        load!(
            "teams.reaction.like" "thumbs-up"
            "teams.reaction.heart" "heart"
            "teams.reaction.clap" "clap"
            "teams.reaction.laugh" "laugh"
            "teams.reaction.wow" "surprise"
            "teams.raiseHand" "raised-hand"
        )
        .into_iter()
        .filter_map(|(action, bytes)| Some((action, crate::media::decode_image(bytes, None)?)))
        .collect()
    });
    images
        .iter()
        .find(|(name, _)| *name == action)
        .map(|(_, image)| image)
}

fn action_icon(action: &str) -> Option<&'static str> {
    Some(match action {
        "teams.toggleMute" => glyphs::ACTION_MIC,
        "teams.toggleCamera" => glyphs::ACTION_VIDEO,
        "teams.shareScreen" => glyphs::ACTION_SHARE,
        "vscode.terminal" => glyphs::ACTION_TERMINAL,
        "vscode.run" => glyphs::ACTION_PLAY,
        "vscode.debug" => glyphs::ACTION_BUG,
        "vscode.git" => glyphs::ACTION_GIT,
        "vscode.search" => glyphs::ACTION_SEARCH,
        "vscode.extensions" => glyphs::ACTION_EXTENSIONS,
        _ => return None,
    })
}

/// The picture of a button: an emoji, an icon or the first letter of its label.
fn symbol(action: &str, name: &str, emoji_size: f32, icon_size: f32, scale: f32) -> AnyElement {
    if let Some(image) = emoji(action) {
        return contain(image, 0.)
            .size(px(emoji_size * scale))
            .into_any_element();
    }
    if let Some(svg) = action_icon(action) {
        return icon(svg, icon_size * scale).into_any_element();
    }
    let letter = name
        .trim()
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    label(letter)
        .size(18.4 * scale)
        .weight(700.)
        .into_any_element()
}

fn brand(
    svg: &'static str,
    size: f32,
    radius: f32,
    color: u32,
    kicker: &'static str,
    kicker_color: u32,
    name: &'static str,
) -> (Div, Div) {
    let logo = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(48.))
        .rounded(px(radius))
        .bg(rgb(color))
        .text_color(rgb(0xffffff))
        .child(icon(svg, size));
    let title = div()
        .child(
            flat(kicker.to_uppercase())
                .size(12.48)
                .weight(650.)
                .spacing(0.04)
                .color(rgb(kicker_color)),
        )
        .child(
            div()
                .mt(px(2.))
                .child(flat(name).size(23.2).weight(700.).spacing(-0.02)),
        );
    (logo, title)
}

/// How a call control looks right now.
struct Call {
    /// Replaces the label of the button.
    name: Option<&'static str>,
    background: u32,
    hover: u32,
    edge: f32,
    glow: bool,
}

impl Home {
    /// Size of a button: it shrinks while held, and for a moment after a click.
    fn button_scale(&self, action: &str, small: f32) -> f32 {
        match &self.ui.scenes.pressed {
            Some((held, until))
                if held == action && until.is_none_or(|until| until > Instant::now()) =>
            {
                small
            }
            _ => 1.0,
        }
    }

    fn deck_button(
        &self,
        action: &str,
        run: impl Fn(&mut Home, &mut Context<Home>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (down, held) = (action.to_string(), action.to_string());
        div()
            .id(SharedString::from(action.to_string()))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |home, _, _, cx| {
                    home.ui.scenes.pressed = Some((down.clone(), None));
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|home, _, _, cx| {
                    home.ui.scenes.pressed = None;
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |home, _, _, cx| {
                let rest = Duration::from_millis(180);
                home.ui.scenes.pressed = Some((held.clone(), Some(Instant::now() + rest)));
                run(home, cx);
                cx.spawn(async move |home, cx| {
                    cx.background_executor().timer(rest).await;
                    let _ = home.update(cx, |_, cx| cx.notify());
                })
                .detach();
                cx.notify();
            }))
    }

    fn call_button(&self, action: &str) -> Call {
        let (status, state) = (&self.teams_status, &self.ui.scenes);
        let on = status.is_connected;
        let muted = if on { status.is_muted } else { state.muted };
        let camera_off = if on {
            !status.is_video_on
        } else {
            state.camera_off
        };
        let sharing = on && status.is_sharing;
        let plain = Call {
            name: None,
            background: GLYPH,
            hover: GLYPH_HOVER,
            edge: 0.06,
            glow: false,
        };
        let danger = |name| Call {
            name: Some(name),
            background: 0x8f2e36,
            hover: 0xad3943,
            edge: 0.12,
            glow: true,
        };
        match action {
            "teams.toggleMute" if muted => danger("Unmute"),
            "teams.toggleCamera" if camera_off => danger("Turn camera on"),
            "teams.shareScreen" if sharing => danger("Stop sharing"),
            "teams.shareScreen" => Call {
                background: 0x5b5fc7,
                hover: 0x6e74d8,
                ..plain
            },
            _ => plain,
        }
    }

    pub fn teams_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let buttons = &crate::teams_plugin().layout.buttons;
        let (reactions, controls): (Vec<_>, Vec<_>) = buttons
            .iter()
            .partition(|button| button.action.starts_with("teams.reaction."));
        let run = |action: &'static str, label: &'static str| {
            move |home: &mut Home, cx: &mut Context<Home>| {
                home.run_action(action, label, None, cx);
                if !home.teams_status.is_connected {
                    match action {
                        "teams.toggleMute" => home.ui.scenes.muted ^= true,
                        "teams.toggleCamera" => home.ui.scenes.camera_off ^= true,
                        _ => {}
                    }
                }
            }
        };
        let reactions: Vec<_> = reactions
            .into_iter()
            .map(|button| {
                let scale = self.button_scale(&button.action, 0.94);
                let group = SharedString::from(format!("group-{}", button.action));
                self.deck_button(&button.action, run(&button.action, &button.label), cx)
                    .group(group.clone())
                    .flex_none()
                    .min_w(px(152.))
                    .px(px(10.))
                    .h(px(185.))
                    .gap(px(12. * scale))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(132. * scale))
                            .rounded(px(26. * scale))
                            .border_1()
                            .border_color(white(0.08))
                            .bg(rgb(GLYPH))
                            .shadow(vec![shadow(8., 20., black(0.22))])
                            .group_hover(group, |style| style.bg(rgb(GLYPH_HOVER)))
                            .child(symbol(&button.action, &button.label, 102., 26., scale)),
                    )
                    .child(
                        label(button.label.clone())
                            .size(14.72 * scale)
                            .weight(600.)
                            .leading(1.15)
                            .color(rgb(0xd2d0ce)),
                    )
            })
            .collect();
        let controls: Vec<_> = controls
            .into_iter()
            .map(|button| {
                let scale = self.button_scale(&button.action, 0.94);
                let look = self.call_button(&button.action);
                let name = look.name.map_or_else(|| button.label.clone(), String::from);
                let group = SharedString::from(format!("group-{}", button.action));
                self.deck_button(&button.action, run(&button.action, &button.label), cx)
                    .group(group.clone())
                    .flex_none()
                    .min_w(px(132.))
                    .px(px(10.))
                    .h(px(155.))
                    .gap(px(8. * scale))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(112. * scale))
                            .rounded(px(24. * scale))
                            .border_1()
                            .border_color(white(look.edge))
                            .bg(rgb(look.background))
                            .text_color(rgb(0xffffff))
                            .when(look.glow, |glyph| {
                                glyph.shadow(vec![shadow(8., 18., alpha(0x8f2e36, 0.28))])
                            })
                            .group_hover(group, move |style| style.bg(rgb(look.hover)))
                            .child(symbol(&button.action, &name, 72., 32., scale)),
                    )
                    .child(
                        label(name)
                            .size(13.12 * scale)
                            .weight(600.)
                            .leading(1.15)
                            .color(rgb(0xc8c6c4)),
                    )
            })
            .collect();
        let (logo, title) = brand(
            glyphs::TEAMS_MARK,
            28.,
            14.,
            0x5b5fc7,
            "Microsoft Teams",
            0xa8a6c3,
            "Meeting",
        );
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .pt(px(20.))
            .pr(px(24.))
            .pb(px(28.))
            .pl(px(SIDE_INSET))
            .text_color(rgb(0xf3f2f1))
            .when(!self.full_backdrop(), |view| {
                view.bg(rgb(0x1b1a1f))
                    .child(radial("teams", 0x5b5fc7, 0.28, |w, h| {
                        (w * 0.12, h * -0.1, 660., 264.)
                    }))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .mb(px(22.))
                    .child(logo.shadow(vec![shadow(10., 24., alpha(0x5b5fc7, 0.35))]))
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .justify_center()
                    .px(px(8.))
                    .pt(px(8.))
                    .pb(px(18.))
                    .child(
                        div().flex_none().mb(px(12.)).child(
                            flat("REACTIONS")
                                .size(12.8)
                                .weight(650.)
                                .spacing(0.06)
                                .color(rgb(0xc8c6c4)),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .flex_wrap()
                            .justify_center()
                            .gap(px(20.))
                            .w_full()
                            .max_w(px(980.))
                            .mx_auto()
                            .children(reactions),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .justify_center()
                    .gap_x(px(22.))
                    .gap_y(px(18.))
                    .px(px(8.))
                    .pt(px(18.))
                    .pb(px(4.))
                    .border_t_1()
                    .border_color(white(0.08))
                    .children(controls),
            )
            .into_any_element()
    }

    pub fn vscode_view(&mut self, view: View, cx: &mut Context<Self>) -> AnyElement {
        let buttons = &crate::editor_plugin().layout.buttons;
        let columns = if view.w <= 640.0 { 2 } else { 3 };
        let rows = buttons.len().div_ceil(columns);
        let gap = 14.0;
        let share = |room: f32, parts: usize| (room - gap * (parts - 1) as f32) / parts as f32;
        let width = share(view.w - SIDE_INSET - 24.0, columns);
        let height = share(view.h - 44.0 - 66.0, rows).max(120.0);
        let tiles: Vec<_> = buttons
            .iter()
            .map(|button| {
                let scale = self.button_scale(&button.action, 0.94);
                let tint = match button.action.as_str() {
                    "vscode.run" => 0x89d185,
                    "vscode.debug" => 0xf14c4c,
                    "vscode.git" => 0xf05133,
                    "vscode.search" => 0x75beff,
                    "vscode.terminal" => 0xd7ba7d,
                    "vscode.extensions" => 0xc586c0,
                    _ => 0x4fc1ff,
                };
                let (action, name) = (button.action.clone(), button.label.clone());
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(width))
                    .h(px(height))
                    .child(
                        self.deck_button(
                            &button.action,
                            move |home, cx| home.run_action(&action, &name, None, cx),
                            cx,
                        )
                        .w(px(width * scale))
                        .h(px(height * scale))
                        .gap(px(8. * scale))
                        .rounded(px(18. * scale))
                        .border_1()
                        .border_color(white(0.05))
                        .bg(rgb(0x252526))
                        .hover(|style| style.bg(rgb(0x2d2d2d)))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(56. * scale))
                                .rounded(px(14. * scale))
                                .bg(alpha(tint, 0.16))
                                .text_color(rgb(tint))
                                .child(symbol(&button.action, &button.label, 56., 34., scale)),
                        )
                        .child(
                            label(button.label.clone())
                                .size(14.4 * scale)
                                .weight(600.)
                                .leading(1.15)
                                .color(rgb(0xe0e0e0)),
                        ),
                    )
            })
            .collect();
        let (logo, title) = brand(
            glyphs::VSCODE_MARK,
            26.,
            12.,
            0x007acc,
            "VS Code / Cursor",
            0x9cdcfe,
            "Workspace",
        );
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .pt(px(20.))
            .pr(px(24.))
            .pb(px(24.))
            .pl(px(SIDE_INSET))
            .when(!self.full_backdrop(), |view| {
                view.bg(rgb(0x1e1e1e)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(4.))
                        .bg(rgb(0x007acc)),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .mb(px(18.))
                    .ml(px(8.))
                    .text_color(rgb(0xf3f3f3))
                    .child(logo)
                    .child(title),
            )
            // One gap wider than needed, so that rounding never moves a tile to the next row.
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(gap))
                    .w(px((width + gap) * columns as f32))
                    .children(tiles),
            )
            .into_any_element()
    }

    /// The bar above scenes that do not fill the window.
    fn deck_header(&self, scene: &str) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .pt(px(10.))
            .pr(px(16.))
            .pb(px(10.))
            .pl(px(SIDE_INSET))
            .border_b_1()
            .border_color(white(0.06))
            .bg(rgb(0x1a1a24))
            .child(flat("AstroDeck").weight(700.).spacing(0.02))
            .child(
                div()
                    .flex_none()
                    .px(px(10.))
                    .py(px(3.))
                    .rounded_full()
                    .bg(rgb(super::ACCENT))
                    .child(
                        flat(scene.to_uppercase())
                            .size(11.2)
                            .weight(600.)
                            .spacing(0.05)
                            .color(rgb(0xffffff)),
                    ),
            )
    }

    pub fn plugin_view(&mut self, index: usize, view: View, cx: &mut Context<Self>) -> AnyElement {
        let Some(plugin) = self.plugins.get(index).cloned() else {
            return centered_note("No active scene").into_any_element();
        };
        let (rows, columns) = (
            plugin.layout.grid.0.max(1) as usize,
            plugin.layout.grid.1.max(1) as usize,
        );
        let needed = plugin.layout.buttons.len().div_ceil(columns);
        let extra = needed.saturating_sub(rows);
        let gap = 12.0;
        let header = 42.0 + 1.0;
        let width = (view.w - SIDE_INSET - 16.0 - gap * (columns - 1) as f32) / columns as f32;
        let room = view.h - header - 32.0 - gap * (rows + extra - 1) as f32 - 120.0 * extra as f32;
        let height = (room / rows as f32).max(120.0);
        let buttons: Vec<_> = plugin
            .layout
            .buttons
            .iter()
            .enumerate()
            .map(|(at, button)| {
                let scale = self.button_scale(&button.action, 0.93);
                let row = at / columns;
                let top = row.min(rows) as f32 * height + row.saturating_sub(rows) as f32 * 120.0;
                let height = if row < rows { height } else { 120.0 };
                let (action, name, spec) = (
                    button.action.clone(),
                    button.label.clone(),
                    button.action_spec.clone(),
                );
                let run = move |home: &mut Home, cx: &mut Context<Home>| {
                    home.run_action(&action, &name, spec.as_ref(), cx);
                };
                let glow = |blur, opacity| shadow(0., blur, alpha(super::ACCENT, opacity));
                div()
                    .absolute()
                    .left(px(SIDE_INSET + (at % columns) as f32 * (width + gap)))
                    .top(px(16.0 + top + row as f32 * gap))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(width))
                    .h(px(height))
                    .child(
                        self.deck_button(&button.action, run, cx)
                            .w(px(width * scale))
                            .h(px(height * scale))
                            .gap(px(8. * scale))
                            .px(px(12. * scale))
                            .rounded(px(16. * scale))
                            .border_1()
                            .border_color(white(0.06))
                            .map(|tile| match scale < 1.0 {
                                true => tile
                                    .bg(rgb(0x36364a))
                                    .shadow(vec![glow(20., 0.4), glow(40., 0.15)]),
                                false => tile.bg(rgb(0x22222e)).hover(move |style| {
                                    style.bg(rgb(0x2c2c3a)).shadow(vec![glow(12., 0.4)])
                                }),
                            })
                            .map(|tile| {
                                match (self.plugin_images.get(&at), &button.image, &button.emoji) {
                                    (Some(image), ..) => {
                                        tile.child(contain(image, 0.).size(px(40. * scale)))
                                    }
                                    (None, Some(_), _) => tile.child(div().size(px(40. * scale))),
                                    (_, _, Some(emoji)) if !emoji.is_empty() => tile
                                        .child(label(emoji.clone()).size(32. * scale).leading(1.)),
                                    _ => tile,
                                }
                            })
                            .child(
                                para(button.label.clone())
                                    .family("Arial")
                                    .center()
                                    .size(12.8 * scale)
                                    .weight(500.)
                                    .leading(1.2)
                                    .color(rgb(super::TEXT_DIM)),
                            ),
                    )
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(self.deck_header(&plugin.id))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .children(buttons),
            )
            .into_any_element()
    }
}
