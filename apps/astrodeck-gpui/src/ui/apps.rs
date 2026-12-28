//! The Apps section of Settings: what the side menu shows, and the user's own websites.
use super::{glyphs, kit::*, nav, scroll, settings::*, text::*};
use crate::{
    settings::{self, Change},
    text_input::{InputEvent, TextInput},
    Home,
};
use astrodeck_core::preferences::CustomViewPref;
use gpui::{
    div, prelude::*, px, rgb, AnyElement, Context, Div, Entity, ScrollHandle, SharedString,
    Stateful, Window,
};

const COLORS: [u32; 12] = [
    0x38bdf8, 0xf3d37a, 0x1db954, 0xff0033, 0xf59e0b, 0x7b83eb, 0x3794ff, 0xf472b6, 0xa78bfa,
    0x34d399, 0xfb7185, 0xe8e8e8,
];

pub struct AppsState {
    form: bool,
    editing: Option<String>,
    name: Entity<TextInput>,
    url: Entity<TextInput>,
    search: Entity<TextInput>,
    icon: String,
    pub color: u32,
    error: Option<String>,
    icons_scroll: ScrollHandle,
}

impl AppsState {
    pub fn new(cx: &mut Context<Home>) -> Self {
        let mut input = |placeholder: &str| {
            let input = cx.new(|cx| TextInput::new(placeholder, cx));
            cx.subscribe(&input, |_: &mut Home, _, _: &InputEvent, cx| cx.notify())
                .detach();
            input
        };
        let state = Self {
            form: false,
            editing: None,
            name: input("News"),
            url: input("https://example.com"),
            search: input(&format!("Search {} icons", glyphs::VIEW_ICONS.len())),
            icon: "globe".into(),
            color: COLORS[0],
            error: None,
            icons_scroll: ScrollHandle::new(),
        };
        state.name.update(cx, |input, _| input.max_chars = Some(40));
        state
    }
}

fn matches_icon(icon: &(&str, &str, &str), query: &str) -> bool {
    let query = query.trim().to_lowercase();
    let id = query.split_whitespace().collect::<Vec<_>>().join("-");
    query.is_empty() || icon.0.contains(&id) || icon.1.to_lowercase().contains(&query)
}

/// A button of this section, which is a bit smaller than the others and has no hover effect.
fn small(look: Look, id: impl Into<SharedString>, text: &'static str, tone: Tone) -> Stateful<Div> {
    let (back, ink) = match tone {
        Tone::Primary => (rgb(look.primary).into(), look.primary_ink),
        Tone::Danger => (clear(), look.danger),
        Tone::Plain => (rgb(look.button).into(), look.ink),
    };
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_h(px(40.))
        .px(px(14.))
        .py(px(10.))
        .rounded(px(8.))
        .bg(back)
        .cursor_pointer()
        .child(label(text).size(14.72).color(rgb(ink)))
}

fn note(look: Look, text: impl Into<SharedString>) -> Div {
    div()
        .mt(px(8.))
        .child(para(text).size(14.08).leading(1.45).color(rgb(look.muted)))
}

fn named(look: Look, name: &'static str) -> Div {
    let name = flat(name).size(14.4).weight(600.).color(rgb(look.ink));
    div().flex().flex_col().gap(px(8.)).mt(px(14.)).child(name)
}

impl Home {
    fn close_app_form(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.ui.settings.apps;
        (state.form, state.editing, state.error) = (false, None, None);
        (state.icon, state.color) = ("globe".into(), COLORS[0]);
        self.ui.settings.pickers.website_open = false;
        self.ui.settings.settle = 3;
        for input in [&state.name, &state.url, &state.search] {
            input.update(cx, |input, cx| input.clear(cx));
        }
        cx.notify();
    }

    /// Opens the form, empty or with an app to change.
    pub fn open_app_form(&mut self, view: Option<CustomViewPref>, cx: &mut Context<Self>) {
        let state = &mut self.ui.settings.apps;
        state.form = true;
        state.error = None;
        self.ui.settings.settle = 3;
        if let Some(view) = view {
            state
                .name
                .update(cx, |input, cx| input.set_text(&view.name, cx));
            state
                .url
                .update(cx, |input, cx| input.set_text(&view.url, cx));
            state.color = hex(&view.color, COLORS[0]);
            state.icon = view.icon;
            state.editing = Some(view.id);
        }
        cx.notify();
    }

    fn save_app_form(&mut self, cx: &mut Context<Self>) {
        let state = &self.ui.settings.apps;
        let name = state.name.read(cx).text().trim().to_string();
        let checked = if name.is_empty() {
            Err("Give the app a name.")
        } else if name.chars().count() > 40 {
            Err("Use a name of 40 characters or fewer.")
        } else {
            settings::normalize_custom_url(&state.url.read(cx).text())
                .map_err(|_| "Enter an http or https website address.")
        };
        let url = match checked {
            Ok(url) => url,
            Err(error) => {
                self.ui.settings.apps.error = Some(error.into());
                return cx.notify();
            }
        };
        let id = state.editing.clone().unwrap_or_else(new_id);
        let view = CustomViewPref {
            id,
            name,
            url,
            icon: state.icon.clone(),
            color: format!("#{:06x}", state.color),
        };
        let mut views = self.preferences.custom_views.clone();
        views.retain(|known| known.id != view.id);
        views.push(view);
        self.store_views(views, cx);
        if self.ui.settings.apps.error.is_none() {
            self.close_app_form(cx);
        }
    }

    fn store_views(&mut self, views: Vec<CustomViewPref>, cx: &mut Context<Self>) {
        let change = Change::CustomViews(views);
        self.ui.settings.apps.error = settings::preview(&self.preferences, change.clone()).err();
        if self.ui.settings.apps.error.is_none() {
            self.save_setting(change, cx);
        }
        cx.notify();
    }

    fn remove_app(&mut self, id: &str, cx: &mut Context<Self>) {
        let views = self
            .preferences
            .custom_views
            .iter()
            .filter(|view| view.id != id)
            .cloned()
            .collect();
        self.store_views(views, cx);
        if self.ui.settings.apps.editing.as_deref() == Some(id) {
            self.close_app_form(cx);
        }
    }

    fn app_switch(
        &mut self,
        look: Look,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.app_enabled(id);
        let key = SharedString::from(format!("switch-{id}"));
        let at = self.step(
            key.clone(),
            f32::from(u8::from(on)),
            220,
            [0.2, 0.8, 0.2, 1.],
            window,
        );
        let id = id.to_string();
        div()
            .id(key)
            .relative()
            .flex_none()
            .w(px(54.))
            .h(px(32.))
            .rounded_full()
            .bg(rgb(if on { look.ink } else { look.track }))
            .cursor_pointer()
            .on_click(cx.listener(move |home, _, _, cx| {
                home.save_setting(
                    Change::AppEnabled {
                        id: id.clone(),
                        enabled: !on,
                    },
                    cx,
                )
            }))
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3. + 22. * at))
                    .size(px(26.))
                    .rounded_full()
                    .bg(rgb(look.thumb))
                    .shadow(vec![
                        shadow(1., 2., alpha(0x111827, 0.28)),
                        shadow(4., 10., alpha(0x111827, 0.16)),
                    ]),
            )
    }

    pub fn apps_section(
        &mut self,
        look: Look,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let item = |svg: &'static str, color: u32, text: Div| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(icon(svg, 36.).color(rgb(color)))
                .child(
                    div()
                        .flex()
                        .flex_auto()
                        .min_w_0()
                        .child(text.flex().flex_col().flex_1().gap(px(2.))),
                )
        };
        let name =
            |name: &str| div().child(para(name.to_string()).weight(600.).color(rgb(look.ink)));
        let mut list = Vec::new();
        for (id, title, color) in nav::APPS {
            let switch = self.app_switch(look, id, window, cx);
            list.push(item(glyphs::app(id), color, name(title)).child(switch));
        }
        for view in self.preferences.custom_views.clone() {
            let switch = self.app_switch(look, &view.id, window, cx);
            let (open, remove, edit) = (view.id.clone(), view.id.clone(), view.clone());
            let actions = div()
                .flex()
                .flex_none()
                .gap(px(8.))
                .child(
                    small(look, format!("open-{open}"), "Open", Tone::Plain).on_click(cx.listener(
                        move |home, _, _, cx| {
                            if home.app_enabled(&open) {
                                home.open_app(&open, cx);
                            }
                        },
                    )),
                )
                .child(
                    small(look, format!("edit-{}", edit.id), "Edit", Tone::Plain).on_click(
                        cx.listener(move |home, _, _, cx| {
                            home.open_app_form(Some(edit.clone()), cx)
                        }),
                    ),
                )
                .child(
                    small(look, format!("remove-{remove}"), "Remove", Tone::Danger)
                        .on_click(cx.listener(move |home, _, _, cx| home.remove_app(&remove, cx))),
                );
            let text = name(&view.name).child(
                div()
                    .w_0()
                    .min_w_full()
                    .child(txt(view.url.clone()).size(13.12).color(rgb(look.muted))),
            );
            list.push(
                item(
                    nav::view_icon(&view.icon),
                    hex(&view.color, COLORS[0]),
                    text,
                )
                .child(actions)
                .child(switch),
            );
        }
        let apps = card(look)
            .p(px(18.))
            .child(title(look, "Apps"))
            .child(note(look, "Turn an app off to take it out of the sidebar. Settings stays available so you can turn it back on."))
            .child(div().flex().flex_col().gap(px(10.)).mt(px(14.)).children(list));
        let second = if self.ui.settings.apps.form {
            self.app_form(look, width - 38., window, cx)
        } else {
            card(look)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .p(px(18.))
                .child(div().child(title(look, "Add a website")).child(description(
                    look,
                    "Show any site as its own app in the sidebar.",
                )))
                .child(
                    small(look, "add-website", "+ Add website", Tone::Primary)
                        .on_click(cx.listener(|home, _, _, cx| home.open_app_form(None, cx))),
                )
        };
        vec![apps.into_any_element(), second.mb_0().into_any_element()]
    }

    fn app_form(
        &mut self,
        look: Look,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.ui.settings.apps;
        let (chosen, color, editing) = (state.icon.clone(), state.color, state.editing.is_some());
        let (name, url, search) = (state.name.clone(), state.url.clone(), state.search.clone());
        let (error, handle) = (state.error.clone(), state.icons_scroll.clone());
        let custom_open = self.ui.settings.pickers.website_open;
        let swatches = COLORS.map(|swatch| {
            div()
                .id(swatch as usize)
                .size(px(28.))
                .rounded_full()
                .bg(rgb(swatch))
                .border_2()
                .border_color(if swatch == color {
                    rgb(look.ink).into()
                } else {
                    clear()
                })
                .cursor_pointer()
                .on_click(cx.listener(move |home, _, _, cx| {
                    home.ui.settings.apps.color = swatch;
                    cx.notify();
                }))
        });
        let custom = div()
            .id("custom-color")
            .w(px(42.))
            .h(px(32.))
            .px(px(2.))
            .py(px(4.))
            .cursor_pointer()
            .child(
                div()
                    .size_full()
                    .border_1()
                    .border_color(rgb(0x777777))
                    .bg(rgb(color)),
            )
            .on_click(cx.listener(|home, _, _, cx| {
                home.ui.settings.pickers.website_open ^= true;
                home.ui.settings.settle = 3;
                cx.notify();
            }));

        let query = search.read(cx).text();
        let found: Vec<_> = glyphs::VIEW_ICONS
            .iter()
            .filter(|icon| matches_icon(icon, &query))
            .collect();
        let room = width - 4. - if scroll::overflows(&handle) { 15. } else { 0. };
        let columns = (((room + 6.) / 58.).floor() as usize).max(1);
        let side = (room - 6. * (columns - 1) as f32) / columns as f32;
        let icons = found.chunks(columns).map(|line| {
            div()
                .flex()
                .gap(px(6.))
                .children(line.iter().map(|&&(id, name, svg)| {
                    let selected = chosen == id;
                    let hint = name.to_string();
                    div()
                        .id(id)
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(side))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(if selected {
                            rgb(color).into()
                        } else {
                            look.line
                        })
                        .when(selected, |cell| cell.bg(alpha(color, 0.16)))
                        .cursor_pointer()
                        .tooltip(move |_, cx| cx.new(|_| crate::NavTooltip(hint.clone())).into())
                        .on_click(cx.listener(move |home, _, _, cx| {
                            home.ui.settings.apps.icon = id.into();
                            cx.notify();
                        }))
                        .child(icon(svg, side - 18.).color(rgb(color)))
                }))
        });
        let icons = div().id("icons").child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(2.))
                .children(icons.collect::<Vec<_>>()),
        );
        let rows = found.len().div_ceil(columns) as f32;
        let tall = (rows * (side + 6.) - 6. + 4.).clamp(4., 280.);
        let field = |home: &Self, input: &Entity<TextInput>, cx: &mut Context<Self>| {
            home.text_field(look, input, false, window, cx).w(px(width))
        };

        let form = card(look)
            .p(px(18.))
            .child(title(look, if editing { "Edit app" } else { "Add a website" }))
            .child(note(look, "Add a site by address. It shows up in the list above and in the sidebar, filling the window with the sidebar still on top. Some sites refuse to be embedded and will stay blank."))
            .child(named(look, "Name").child(field(self, &name, cx)))
            .child(named(look, "Website address").child(field(self, &url, cx)));
        let search = field(self, &search, cx);
        let icon_list = scroll::scroller("icons", &handle, look.bar(), icons, cx).h(px(tall));
        let color_field = named(look, "Sidebar color")
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .children(swatches)
                    .child(custom),
            )
            .when(custom_open, |field| {
                field.child(self.website_picker(window, cx))
            });
        form.child(color_field)
            .child(
                named(look, "Icon")
                    .child(search)
                    .child(icon_list)
                    .when(found.is_empty(), |field| {
                        field.child(note(look, "No icons match that search."))
                    }),
            )
            .when_some(error, |form, error| {
                form.child(
                    div().mt(px(8.)).child(
                        para(error)
                            .size(14.08)
                            .leading(1.45)
                            .color(rgb(look.danger)),
                    ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .mt(px(16.))
                    .child(
                        small(look, "cancel-app", "Cancel", Tone::Plain)
                            .on_click(cx.listener(|home, _, _, cx| home.close_app_form(cx))),
                    )
                    .child(
                        small(
                            look,
                            "save-app",
                            if editing { "Save app" } else { "Add app" },
                            Tone::Primary,
                        )
                        .on_click(cx.listener(|home, _, _, cx| home.save_app_form(cx))),
                    ),
            )
    }
}

fn new_id() -> String {
    let part = || (crate::chance() * 65535.) as u32;
    format!(
        "view-{:04x}{:04x}{:04x}{:04x}",
        part(),
        part(),
        part(),
        part()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_found_by_id_or_name() {
        let count = |query| {
            glyphs::VIEW_ICONS
                .iter()
                .filter(|icon| matches_icon(icon, query))
                .count()
        };
        assert_eq!(count("  "), glyphs::VIEW_ICONS.len());
        assert!(count("Music Notes") >= 1);
        assert!(count("music-notes") >= 1);
        assert_eq!(count("no such icon"), 0);
    }

    #[test]
    fn new_ids_are_accepted_by_both_apps() {
        let id = new_id();
        assert_eq!(id.len(), "view-0000000000000001".len());
        assert!(id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'));
    }
}
