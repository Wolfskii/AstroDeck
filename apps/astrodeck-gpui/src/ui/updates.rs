//! Release notes and the question whether to install an update.
use super::{kit::*, scroll, settings::brighter, text::*, ACCENT, TEXT, TEXT_DIM};
use crate::{settings::Change, Home};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, Div, Hsla, Stateful};

#[derive(Clone, Copy)]
pub struct NoteColors {
    pub heading: u32,
    pub text: u32,
    pub back: u32,
    pub border: Hsla,
    pub mark: u32,
    pub bar: scroll::Bar,
}

#[derive(Debug, PartialEq)]
enum Note {
    Heading(String),
    List(Vec<String>),
    Paragraph(String),
}

fn parse(body: &str) -> Vec<Note> {
    let mut notes = Vec::new();
    for line in body.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let hashes = line.len() - line.trim_start_matches('#').len();
        let rest = &line[hashes..];
        if (1..=6).contains(&hashes) && rest.starts_with(char::is_whitespace) {
            notes.push(Note::Heading(rest.trim().into()));
            continue;
        }
        let item = line
            .strip_prefix(['-', '*'])
            .filter(|rest| rest.starts_with(char::is_whitespace));
        match (item, notes.last_mut()) {
            (Some(item), Some(Note::List(items))) => items.push(item.trim().into()),
            (Some(item), _) => notes.push(Note::List(vec![item.trim().into()])),
            _ => notes.push(Note::Paragraph(line.into())),
        }
    }
    notes
}

impl Home {
    pub fn release_notes(&self, body: &str, colors: NoteColors, cx: &mut Context<Self>) -> Div {
        let text = |text: String| para(text).size(14.4).leading(1.55).color(rgb(colors.text));
        let notes = parse(body);
        if notes.is_empty() {
            return div().child(text("No release notes were provided.".into()));
        }
        let blocks = notes.into_iter().map(|note| match note {
            Note::Heading(heading) => div().mb(px(10.)).child(
                para(heading)
                    .size(15.68)
                    .weight(700.)
                    .leading(1.55)
                    .color(rgb(colors.heading)),
            ),
            Note::List(items) => {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .pl(px(20.))
                    .children(items.into_iter().map(|item| {
                        let mark = div()
                            .absolute()
                            .left(px(-15.))
                            .top(px(10.))
                            .size(px(5.))
                            .rounded_full()
                            .bg(rgb(colors.mark));
                        div().relative().child(mark).child(text(item))
                    }))
            }
            Note::Paragraph(paragraph) => div().child(text(paragraph)),
        });
        let handle = &self.ui.settings.notes_scroll;
        let inside = div().px(px(16.)).py(px(14.)).children(blocks);
        scroll::scroller(
            "release-notes",
            handle,
            colors.bar,
            div().id("release-notes").child(inside),
            cx,
        )
        .flex_none()
        .max_h(px(220.))
        .overflow_hidden()
        .rounded(px(10.))
        .border_1()
        .border_color(colors.border)
        .bg(rgb(colors.back))
    }

    fn skip_update(&mut self, cx: &mut Context<Self>) {
        self.update_prompt = false;
        if let Some(version) = self
            .update_info
            .as_ref()
            .and_then(|info| info.latest_version.clone())
        {
            self.log("Updater", format!("Skipping update {version}"));
            self.save_setting(Change::SkippedUpdate(version), cx);
        }
        cx.notify();
    }

    /// Whether the question about an update is on screen.
    pub fn update_asked(&self) -> bool {
        self.update_prompt && self.update_info.as_ref().is_some_and(|info| info.available)
    }

    /// The question at startup, on top of everything else.
    pub fn update_dialog(&mut self, view: View, cx: &mut Context<Self>) -> Option<AnyElement> {
        let info = self.update_info.clone().filter(|_| self.update_asked())?;
        let installing = self.update_install_result.is_some();
        let button = |id: &'static str, text: &'static str, back: u32, ink: u32| -> Stateful<Div> {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .px(px(14.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(back))
                .cursor_pointer()
                .hover(move |style| style.bg(rgb(brighter(back))))
                .child(label(text).size(13.6).weight(700.).color(rgb(ink)))
        };
        let colors = NoteColors {
            heading: TEXT,
            text: TEXT_DIM,
            back: 0x0f0f13,
            border: white(0.06),
            mark: ACCENT,
            bar: scroll::Bar::dark(),
        };
        let heading = div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .child(
                        div().mb(px(6.)).child(
                            flat("SOFTWARE UPDATE")
                                .size(12.)
                                .spacing(0.08)
                                .color(rgb(TEXT_DIM)),
                        ),
                    )
                    .child(
                        para(format!(
                            "Version {} is available",
                            info.latest_version.unwrap_or_default()
                        ))
                        .size(21.6)
                        .weight(700.)
                        .color(rgb(TEXT)),
                    ),
            )
            .child(
                div()
                    .id("close-update")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded(px(8.))
                    .text_color(rgb(TEXT_DIM))
                    .cursor_pointer()
                    .hover(|style| style.bg(white(0.08)).text_color(rgb(TEXT)))
                    .on_click(cx.listener(|home, _, _, cx| {
                        home.update_prompt = false;
                        cx.notify();
                    }))
                    .child(label("×").size(22.4).leading(1.)),
            );
        let actions = div()
            .flex()
            .justify_end()
            .gap(px(10.))
            .mt(px(16.))
            .child(
                button("skip-update", "Skip this version", 0x262626, TEXT)
                    .on_click(cx.listener(|home, _, _, cx| home.skip_update(cx))),
            )
            .child(
                button("later-update", "No, later", 0x262626, TEXT).on_click(cx.listener(
                    |home, _, _, cx| {
                        home.update_prompt = false;
                        cx.notify();
                    },
                )),
            )
            .child(if installing {
                button("run-update", "Installing…", 0x111111, 0xffffff).opacity(0.55)
            } else {
                button("run-update", "Yes, update now", 0x111111, 0xffffff)
                    .on_click(cx.listener(|home, _, _, cx| home.install_update(cx)))
            });
        let dialog = div()
            .id("update-dialog")
            .w(px((view.w - 48.).min(560.)))
            .max_h(px((view.h - 48.).min(680.)))
            .overflow_y_scroll()
            .p(px(24.))
            .rounded(px(16.))
            .border_1()
            .border_color(white(0.06))
            .bg(rgb(0x1a1a24))
            .shadow(vec![shadow(22., 60., black(0.45))])
            .child(heading)
            .child(
                div().mt(px(16.)).mb(px(12.)).child(
                    para("Would you like to install it now? AstroDeck will close and run the installer.")
                        .size(15.2)
                        .color(rgb(TEXT_DIM)),
                ),
            )
            .child(self.release_notes(info.release_notes.as_deref().unwrap_or_default(), colors, cx))
            .when_some(self.ui.settings.update_error.clone(), |dialog, error| {
                dialog.child(div().mt(px(10.)).child(para(error).size(14.4).color(rgb(0xfca5a5))))
            })
            .child(actions);
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.))
                .bg(alpha(0x08080e, 0.62))
                .child(dialog)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_have_headings_lists_and_paragraphs() {
        let notes = parse("## What's new\r\n\r\n- One\n* Two\n\nPlain\n#hash\n-dash\n- Three");
        let text = |text: &str| text.to_string();
        assert_eq!(
            notes,
            [
                Note::Heading(text("What's new")),
                Note::List(vec![text("One"), text("Two")]),
                Note::Paragraph(text("Plain")),
                Note::Paragraph(text("#hash")),
                Note::Paragraph(text("-dash")),
                Note::List(vec![text("Three")]),
            ]
        );
        assert!(parse(" \n").is_empty());
    }
}
