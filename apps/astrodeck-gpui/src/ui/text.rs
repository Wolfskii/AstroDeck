//! A text element that lays out like the browser: rounded font metrics, `letter-spacing`,
//! word wrapping, `line-clamp` and ellipsis.
use gpui::{
    fill, point, px, size, App, AvailableSpace, Bounds, Element, ElementId, FontWeight,
    GlobalElementId, Hsla, IntoElement, LayoutId, Pixels, RenderImage, ShapedLine, SharedString,
    Size, Style, TextAlign, TextRun, Window,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

pub struct Txt {
    text: SharedString,
    size: Option<f32>,
    weight: Option<f32>,
    color: Option<Hsla>,
    family: Option<SharedString>,
    spacing: f32,
    line_height: Option<f32>,
    max_lines: Option<usize>,
    wrap: bool,
    align: Option<TextAlign>,
    underline: bool,
    break_words: bool,
}

/// One line of text; it is cut with an ellipsis when it does not fit.
pub fn txt(text: impl Into<SharedString>) -> Txt {
    Txt {
        text: text.into(),
        size: None,
        weight: None,
        color: None,
        family: None,
        spacing: 0.0,
        line_height: None,
        max_lines: Some(1),
        wrap: false,
        align: None,
        underline: false,
        break_words: false,
    }
}

/// One line of text that is never cut or wrapped; it runs over its box when it has to.
pub fn flat(text: impl Into<SharedString>) -> Txt {
    Txt {
        max_lines: None,
        ..txt(text)
    }
}

/// Text that wraps over as many lines as it needs.
pub fn para(text: impl Into<SharedString>) -> Txt {
    Txt {
        max_lines: None,
        wrap: true,
        ..txt(text)
    }
}

#[allow(dead_code)]
impl Txt {
    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = Some(weight);
        self
    }
    pub fn color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
    pub fn family(mut self, family: impl Into<SharedString>) -> Self {
        self.family = Some(family.into());
        self
    }
    /// `letter-spacing`, in em.
    pub fn spacing(mut self, em: f32) -> Self {
        self.spacing = em;
        self
    }
    /// `line-height` as a multiple of the font size. The default is CSS `normal`.
    pub fn leading(mut self, multiple: f32) -> Self {
        self.line_height = Some(multiple);
        self
    }
    pub fn clamp(mut self, lines: usize) -> Self {
        self.max_lines = Some(lines);
        self.wrap = lines > 1;
        self
    }
    pub fn center(mut self) -> Self {
        self.align = Some(TextAlign::Center);
        self
    }
    pub fn right(mut self) -> Self {
        self.align = Some(TextAlign::Right);
        self
    }
    /// `overflow-wrap: break-word`
    pub fn break_words(mut self) -> Self {
        self.break_words = true;
        self
    }
    pub fn underlined(mut self, underline: bool) -> Self {
        self.underline = underline;
        self
    }
}

struct Paragraph {
    line: ShapedLine,
    /// Byte offsets where a new line may start.
    breaks: Vec<usize>,
}

pub struct Shaped {
    /// The width of the last layout, before it was rounded to whole pixels.
    laid: Cell<f32>,
    paragraphs: Vec<Paragraph>,
    ellipsis: ShapedLine,
    ascent: f32,
    descent: f32,
    line_height: f32,
    spacing: f32,
    max_lines: Option<usize>,
    wrap: bool,
    break_words: bool,
}

struct Row {
    paragraph: usize,
    start: usize,
    end: usize,
    width: f32,
    ellipsis: bool,
}

/// Chromium rounds ascent, descent and line gap separately for `line-height: normal`.
fn line_gap_em(family: &str) -> f32 {
    match family {
        "Arial" | "Arial Narrow" => 0.0327,
        _ => 0.0,
    }
}

/// The face Chromium picks for a CSS weight on Windows: neither family has every weight.
fn css_weight(family: &str, weight: f32) -> f32 {
    let arial = family.starts_with("Arial") || family == "Consolas";
    match weight {
        w if w <= 300.0 && !arial => 300.0,
        w if w <= 350.0 && !arial => 350.0,
        w if w <= 450.0 || (arial && w <= 500.0) => 400.0,
        w if w <= 600.0 && !arial => 600.0,
        w if w < 800.0 => 700.0,
        _ => 900.0,
    }
}

impl Shaped {
    fn x(&self, paragraph: &Paragraph, index: usize) -> f32 {
        let x = f32::from(paragraph.line.x_for_index(index));
        if self.spacing == 0.0 {
            return x;
        }
        x + self.spacing * paragraph.line.text[..index].chars().count() as f32
    }

    fn natural_width(&self) -> f32 {
        self.paragraphs
            .iter()
            .map(|p| self.x(p, p.line.text.len()))
            .fold(0.0, f32::max)
    }

    fn longest_word(&self) -> f32 {
        let mut longest = 0.0_f32;
        for p in &self.paragraphs {
            let mut start = 0;
            for &end in p.breaks.iter().chain([&p.line.text.len()]) {
                let trimmed = start + p.line.text[start..end].trim_end().len();
                longest = longest.max(self.x(p, trimmed) - self.x(p, start));
                start = end;
            }
        }
        longest
    }

    fn rows(&self, width: Option<f32>) -> Vec<Row> {
        let slack = if self.wrap { 0.05 } else { 0.6 };
        let limit = width.map_or(f32::INFINITY, |width| width + slack);
        let mut rows = Vec::new();
        for (index, p) in self.paragraphs.iter().enumerate() {
            let text = &p.line.text;
            let mut start = 0;
            loop {
                let from = self.x(p, start);
                let last = self.max_lines == Some(rows.len() + 1);
                let rest = self.x(p, text.len()) - from;
                if rest <= limit || (!self.wrap && self.max_lines.is_none()) {
                    rows.push(Row {
                        paragraph: index,
                        start,
                        end: text.len(),
                        width: rest,
                        ellipsis: false,
                    });
                    break;
                }
                if last {
                    let room = limit - f32::from(self.ellipsis.width) - self.spacing;
                    let end = text[start..]
                        .char_indices()
                        .map(|(i, c)| start + i + c.len_utf8())
                        .take_while(|&end| self.x(p, end) - from <= room)
                        .last()
                        .unwrap_or(start);
                    rows.push(Row {
                        paragraph: index,
                        start,
                        end,
                        width: self.x(p, end) - from + f32::from(self.ellipsis.width),
                        ellipsis: true,
                    });
                    break;
                }
                let fits = |end: usize| {
                    let trimmed = start + text[start..end].trim_end().len();
                    self.x(p, trimmed) - from <= limit
                };
                let next = p
                    .breaks
                    .iter()
                    .copied()
                    .filter(|&b| b > start)
                    .take_while(|&b| fits(b))
                    .last()
                    .or_else(|| {
                        if !self.break_words {
                            let next = p.breaks.iter().copied().find(|&b| b > start);
                            return Some(next.unwrap_or(text.len()));
                        }
                        text[start..]
                            .char_indices()
                            .map(|(i, c)| start + i + c.len_utf8())
                            .take_while(|&b| fits(b))
                            .last()
                    })
                    .unwrap_or_else(|| {
                        start + text[start..].chars().next().map_or(1, char::len_utf8)
                    });
                let end = start + text[start..next].trim_end().len();
                rows.push(Row {
                    paragraph: index,
                    start,
                    end,
                    width: self.x(p, end) - from,
                    ellipsis: false,
                });
                start = next;
                if start >= text.len() {
                    break;
                }
            }
            if self.max_lines.is_some_and(|max| rows.len() >= max) {
                break;
            }
        }
        rows
    }

    fn measure(
        &self,
        known: Size<Option<Pixels>>,
        available: Size<AvailableSpace>,
    ) -> Size<Pixels> {
        let width = known.width.map(f32::from).or(match available.width {
            AvailableSpace::Definite(width) => Some(f32::from(width)),
            AvailableSpace::MinContent if self.wrap => Some(self.longest_word().ceil()),
            _ => None,
        });
        let rows = self.rows(width);
        self.laid.set(width.unwrap_or(f32::NAN));
        let widest = rows.iter().map(|row| row.width).fold(0.0, f32::max);
        size(
            known.width.unwrap_or(px(widest)),
            px(rows.len() as f32 * self.line_height),
        )
    }
}

impl Txt {
    fn shape(&self, window: &mut Window) -> Shaped {
        let mut style = window.text_style();
        if let Some(family) = &self.family {
            style.font_family = family.clone();
        }
        let weight = self.weight.unwrap_or(style.font_weight.0);
        style.font_weight = FontWeight(css_weight(&style.font_family, weight));
        let font_size = self
            .size
            .unwrap_or_else(|| f32::from(style.font_size.to_pixels(window.rem_size())));
        let font = style.font();
        let system = window.text_system().clone();
        let font_id = system.resolve_font(&font);
        let ascent = f32::from(system.ascent(font_id, px(font_size))).round();
        let descent = f32::from(system.descent(font_id, px(font_size)))
            .abs()
            .round();
        let gap = (line_gap_em(&style.font_family) * font_size).round();
        let run = |len| TextRun {
            len,
            font: font.clone(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shape = |text: SharedString| {
            let runs = [run(text.len())];
            system.shape_line(text, px(font_size), &runs, None)
        };
        let paragraphs = self
            .text
            .split('\n')
            .map(|text| {
                let breaks = text
                    .char_indices()
                    .zip(text.chars().skip(1))
                    .filter(|((_, c), next)| {
                        (c.is_whitespace() && !next.is_whitespace())
                            || (*c == '-' && next.is_alphanumeric())
                    })
                    .map(|((i, c), _)| i + c.len_utf8())
                    .collect();
                Paragraph {
                    line: shape(text.to_string().into()),
                    breaks,
                }
            })
            .collect();
        Shaped {
            laid: Cell::new(f32::NAN),
            paragraphs,
            ellipsis: shape("…".into()),
            ascent,
            descent,
            line_height: self
                .line_height
                .map_or(ascent + descent + gap, |multiple| multiple * font_size),
            spacing: self.spacing * font_size,
            max_lines: self.max_lines,
            wrap: self.wrap,
            break_words: self.break_words,
        }
    }
}

/// A color emoji with its baseline 1.2 em down and 0.2 em of room on the left. gpui itself mixes up
/// red and blue on Windows and leaves out gradients. The size is in device pixels.
fn emoji_picture(emoji: &str, font_size: f32) -> Option<Arc<RenderImage>> {
    use resvg::{tiny_skia, usvg};
    type Known = HashMap<(String, u32), Option<Arc<RenderImage>>>;
    static FONTS: OnceLock<Option<Arc<usvg::fontdb::Database>>> = OnceLock::new();
    static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let folder = std::env::var_os("WINDIR")?;
        let mut fonts = usvg::fontdb::Database::new();
        fonts
            .load_font_file(
                std::path::Path::new(&folder)
                    .join("Fonts")
                    .join("seguiemj.ttf"),
            )
            .ok()?;
        Some(Arc::new(fonts))
    });
    let fonts = fonts.as_ref()?;
    let mut known = KNOWN.get_or_init(Default::default).lock().ok()?;
    let entry = known.entry((emoji.to_string(), font_size.to_bits()));
    entry
        .or_insert_with(|| {
            let side = font_size * 1.8;
            let text = emoji.replace('&', "&amp;").replace('<', "&lt;");
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{side}\" height=\"{side}\"><text x=\"{}\" y=\"{}\" font-family=\"Segoe UI Emoji\" font-size=\"{font_size}\">{text}</text></svg>",
                font_size * 0.2,
                font_size * 1.2,
            );
            let options = usvg::Options { fontdb: fonts.clone(), ..Default::default() };
            let tree = usvg::Tree::from_str(&svg, &options).ok()?;
            let mut pixmap = tiny_skia::Pixmap::new(side.ceil() as u32, side.ceil() as u32)?;
            resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
            let (width, height) = (pixmap.width(), pixmap.height());
            let pixels = pixmap.pixels().iter().flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.blue(), color.green(), color.red(), color.alpha()]
            });
            let image = image::RgbaImage::from_raw(width, height, pixels.collect())?;
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
        })
        .clone()
}

/// Draws an emoji with its baseline at `at`; false when there is no picture for it.
fn paint_emoji(
    emoji: &str,
    at: gpui::Point<Pixels>,
    font_size: Pixels,
    window: &mut Window,
) -> bool {
    let factor = window.scale_factor();
    let Some(picture) = emoji_picture(emoji, f32::from(font_size) * factor) else {
        return false;
    };
    let snap = |place: Pixels| px((f32::from(place) * factor).round() / factor);
    let origin = point(snap(at.x - font_size * 0.2), snap(at.y - font_size * 1.2));
    let bounds = Bounds::new(
        origin,
        picture
            .size(0)
            .map(|side| px(i32::from(side) as f32 / factor)),
    );
    window
        .paint_image(bounds, Default::default(), picture, 0, false)
        .is_ok()
}

pub fn paint_glyphs(
    line: &ShapedLine,
    range: std::ops::Range<usize>,
    origin: gpui::Point<Pixels>,
    spacing: f32,
    color: Hsla,
    window: &mut Window,
) {
    let from = line.x_for_index(range.start);
    for run in &line.runs {
        for (index, glyph) in run.glyphs.iter().enumerate() {
            if !range.contains(&glyph.index) {
                continue;
            }
            let shift = if spacing == 0.0 {
                0.0
            } else {
                spacing * line.text[range.start..glyph.index].chars().count() as f32
            };
            let at = origin + point(glyph.position.x - from + px(shift), glyph.position.y);
            if glyph.is_emoji {
                // One emoji may be several characters.
                let next = run.glyphs[index + 1..]
                    .iter()
                    .map(|next| next.index)
                    .find(|&next| next > glyph.index);
                let rest = &line.text[glyph.index..next.unwrap_or(line.text.len())];
                if paint_emoji(rest, at, line.font_size, window) {
                    continue;
                }
            }
            let _ = if glyph.is_emoji {
                window.paint_emoji(at, run.font_id, glyph.id, line.font_size)
            } else {
                window.paint_glyph(at, run.font_id, glyph.id, line.font_size, color)
            };
        }
    }
}

impl IntoElement for Txt {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Txt {
    type RequestLayoutState = Rc<Shaped>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let shaped = Rc::new(self.shape(window));
        let measured = shaped.clone();
        let mut style = Style::default();
        if self.max_lines.is_some() {
            // A single line may shrink below its natural width, as with `min-width: 0`.
            style.min_size.width = px(0.).into();
        }
        let id = window.request_measured_layout(style, move |known, available, _, _| {
            measured.measure(known, available)
        });
        (id, shaped)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        shaped: &mut Self::RequestLayoutState,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let style = window.text_style();
        let color = self.color.unwrap_or(style.color);
        let align = self.align.unwrap_or(style.text_align);
        let width = f32::from(bounds.size.width);
        let half_leading = ((shaped.line_height - shaped.ascent - shaped.descent) / 2.0).floor();
        let natural = shaped.natural_width();
        // Allow for the pixel rounding of the layout engine.
        let laid = shaped.laid.get();
        let rows = shaped.rows(Some(if shaped.wrap && (laid - width).abs() <= 1.0 {
            laid
        } else if natural <= width + 1.5 {
            natural
        } else {
            width
        }));
        for (index, row) in rows.iter().enumerate() {
            let left = match align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (width - row.width) / 2.0,
                TextAlign::Right => width - row.width,
            };
            let top = index as f32 * shaped.line_height;
            let origin =
                bounds.origin + point(px(left), px((top + half_leading + shaped.ascent).round()));
            let line = &shaped.paragraphs[row.paragraph].line;
            paint_glyphs(
                line,
                row.start..row.end,
                origin,
                shaped.spacing,
                color,
                window,
            );
            if row.ellipsis {
                let at = point(px(row.width) - shaped.ellipsis.width, px(0.));
                paint_glyphs(&shaped.ellipsis, 0..3, origin + at, 0.0, color, window);
            }
            if self.underline {
                window.paint_quad(fill(
                    Bounds::new(origin + point(px(0.), px(2.)), size(px(row.width), px(1.))),
                    color,
                ));
            }
        }
    }
}

/// Part of a text with code in it.
pub enum Piece {
    Text(String),
    Code(String),
}

/// Text that wraps between words, with code on small chips in between.
pub fn rich(pieces: Vec<Piece>, size: f32, leading: f32, color: u32, chip: u32) -> Rich {
    Rich {
        pieces,
        size,
        leading,
        color: gpui::rgb(color).into(),
        chip: gpui::rgb(chip).into(),
    }
}

pub struct Rich {
    pieces: Vec<Piece>,
    size: f32,
    leading: f32,
    color: Hsla,
    chip: Hsla,
}

struct Atom {
    line: ShapedLine,
    code: bool,
    /// Width without the spaces at the end, and with them.
    width: f32,
    advance: f32,
    /// A new line may start after it.
    breaks: bool,
}

pub struct RichLines {
    laid: Cell<f32>,
    atoms: Vec<Atom>,
    line_height: f32,
}

impl RichLines {
    /// Where every atom goes: its left edge and its line. Also the width of the widest line.
    fn place(&self, width: Option<f32>) -> (Vec<(f32, usize)>, f32) {
        let (mut places, mut x, mut line, mut widest) = (Vec::new(), 0.0_f32, 0, 0.0_f32);
        let mut index = 0;
        while index < self.atoms.len() {
            let end = (index..self.atoms.len())
                .find(|&at| self.atoms[at].breaks)
                .unwrap_or(self.atoms.len() - 1);
            let group = &self.atoms[index..=end];
            let last = &group[group.len() - 1];
            let length =
                group.iter().map(|atom| atom.advance).sum::<f32>() - last.advance + last.width;
            if x > 0.0 && width.is_some_and(|width| x + length > width + 0.05) {
                (x, line) = (0.0, line + 1);
            }
            for atom in group {
                places.push((x, line));
                widest = widest.max(x + atom.width);
                x += atom.advance;
            }
            index = end + 1;
        }
        (places, widest)
    }
}

impl IntoElement for Rich {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

const CHIP_PADDING: f32 = 5.0;

impl Element for Rich {
    type RequestLayoutState = Rc<RichLines>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let system = window.text_system().clone();
        let mut atoms = Vec::new();
        for piece in &self.pieces {
            let (words, code): (Vec<&str>, bool) = match piece {
                Piece::Text(text) => (text.split_inclusive(' ').collect(), false),
                Piece::Code(text) => (vec![text], true),
            };
            for word in words {
                let mut font = style.font();
                if code {
                    font.family = "Consolas".into();
                }
                let size = px(if code { self.size * 0.8 } else { self.size });
                let shape = |text: &str| {
                    let run = TextRun {
                        len: text.len(),
                        font: font.clone(),
                        color: self.color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    system.shape_line(text.to_string().into(), size, &[run], None)
                };
                let line = shape(word);
                let padding = if code { CHIP_PADDING * 2.0 } else { 0.0 };
                atoms.push(Atom {
                    width: line.x_for_index(word.trim_end().len()).into(),
                    advance: f32::from(line.width) + padding,
                    breaks: word.ends_with(' '),
                    code,
                    line,
                });
                if code {
                    let atom = atoms.last_mut().expect("just added");
                    atom.width = atom.advance;
                }
            }
        }
        let lines = Rc::new(RichLines {
            laid: Cell::new(f32::NAN),
            atoms,
            line_height: self.size * self.leading,
        });
        let measured = lines.clone();
        let id = window.request_measured_layout(Style::default(), move |known, available, _, _| {
            let width = known.width.map(f32::from).or(match available.width {
                AvailableSpace::Definite(width) => Some(f32::from(width)),
                AvailableSpace::MinContent => Some(0.0),
                AvailableSpace::MaxContent => None,
            });
            measured.laid.set(width.unwrap_or(f32::NAN));
            let (places, widest) = measured.place(width);
            let count = places.last().map_or(0, |place| place.1 + 1);
            size(
                known.width.unwrap_or(px(widest)),
                px(count as f32 * measured.line_height),
            )
        });
        (id, lines)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        lines: &mut Self::RequestLayoutState,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let rounded = |value: Pixels| f32::from(value).round();
        let (width, laid) = (f32::from(bounds.size.width), lines.laid.get());
        let (places, _) = lines.place(Some(if (laid - width).abs() <= 1.0 {
            laid
        } else {
            width + 0.5
        }));
        let Some(text) = lines
            .atoms
            .iter()
            .find(|atom| !atom.code)
            .or(lines.atoms.first())
        else {
            return;
        };
        let (ascent, descent) = (rounded(text.line.ascent), rounded(text.line.descent.abs()));
        let half_leading = ((lines.line_height - ascent - descent) / 2.0).floor();
        for (atom, (x, line)) in lines.atoms.iter().zip(places) {
            let base = (line as f32 * lines.line_height + half_leading + ascent).round();
            let mut at = bounds.origin + point(px(x), px(base));
            if atom.code {
                let (up, down) = (rounded(atom.line.ascent), rounded(atom.line.descent.abs()));
                let area = Bounds::new(
                    at - point(px(0.), px(up + 1.)),
                    size(px(atom.advance), px(up + down + 2.)),
                );
                window.paint_quad(fill(area, self.chip).corner_radii(px(4.)));
                at.x += px(CHIP_PADDING);
            }
            paint_glyphs(
                &atom.line,
                0..atom.line.text.len(),
                at,
                0.0,
                self.color,
                window,
            );
        }
    }
}
