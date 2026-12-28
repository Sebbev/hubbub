//! One chat message. Text is shaped and wrapped once per width, then reused.

use crate::{
    effects,
    images::{ImageStore, Picture},
    theme::{Palette, readable},
};
use chat_core::{
    Emote, Message, Token,
    badges::{Badge, BadgeArt, BadgeIndex},
    emotes::effect,
    message::{Kind, apply_emotes, is_overlay},
    settings::Animation,
};
use gpui::{
    App, AvailableSpace, Bounds, Corners, CursorStyle, DispatchPhase, Element, ElementId, Font,
    FontWeight, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ShapedLine, SharedString, Style,
    TextAlign, TextRun, Window, fill, font, point, px, quad, relative, size,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
};

/// Everything that decides how rows look. A change makes a new one.
#[derive(Clone)]
pub struct RowStyle {
    pub revision: u64,
    pub palette: Palette,
    pub font: SharedString,
    pub font_size: Pixels,
    pub emote_height: Pixels,
    pub spacing: Pixels,
    pub timestamps: bool,
    pub badges: bool,
    /// Pictures for badges. Empty until they are loaded.
    pub badge_art: Arc<BadgeIndex>,
    pub alternate: bool,
    pub animation: Animation,
    /// Don't show what removed messages said.
    pub hide_removed: bool,
    /// What the user wrote about people, by ID.
    pub notes: HashMap<String, String>,
    /// Everything is by the same person, over many days, so it says when but not who.
    pub one_person: bool,
}

impl RowStyle {
    /// For what one person wrote, in their popup.
    pub fn for_one_person(&self) -> Self {
        Self {
            revision: self.revision,
            palette: Palette { background: self.palette.surface, ..self.palette.clone() },
            font: self.font.clone(),
            font_size: px(12.5),
            emote_height: px(24.),
            spacing: px(6.),
            timestamps: true,
            badges: false,
            badge_art: Arc::default(),
            alternate: false,
            animation: Animation::Never,
            hide_removed: self.hide_removed,
            notes: HashMap::new(),
            one_person: true,
        }
    }

    fn text_height(&self) -> Pixels {
        (self.font_size * 1.45).round()
    }

    fn small(&self) -> Pixels {
        (self.font_size * 0.82).round()
    }
}

/// Something in a row that reacts to the mouse.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    User,
    Mention(String),
    Link(String),
    /// With what to call it.
    Emote(String),
    /// The badge's title.
    Badge(String),
    /// What the user wrote about them.
    Note(String),
}

enum Kind_ {
    Text(Rc<ShapedLine>),
    /// Small label on a tinted background.
    Chip(Rc<ShapedLine>, Hsla),
    /// With what [`effect`]s, together.
    Emote(Arc<Emote>, u32),
    Badge(Arc<BadgeArt>),
    /// Marks someone the user wrote a note about.
    Note,
}

struct Piece {
    at: Point<Pixels>,
    width: Pixels,
    height: Pixels,
    kind: Kind_,
    hit: Option<Hit>,
    line: usize,
    /// Which part of the row's text this is, if it can be selected.
    span: Option<Range<usize>>,
}

/// What can be selected and copied of a row, the same however it is wrapped.
#[derive(Debug, Default, PartialEq)]
pub struct Plain {
    pub text: String,
    /// Where the name of who wrote it is.
    pub name: Range<usize>,
}

impl Plain {
    fn new(message: &Message, shown: Shown) -> Self {
        let mut plain = Self::default();
        match shown {
            Shown::Nothing => {}
            Shown::Removed => plain.words(REMOVED),
            Shown::All => {
                if let Some(system) = &message.system {
                    plain.words(system);
                }
                if message.system.is_none() || !message.text.is_empty() {
                    if !plain.text.is_empty() {
                        plain.text.push('\n');
                    }
                    let start = plain.text.len();
                    plain.words(&written_name(message));
                    plain.name = start..plain.text.len();
                    for token in &message.tokens {
                        match token {
                            Token::Text(text) | Token::Link(text) => plain.words(text),
                            Token::Mention(name) => plain.words(&format!("@{name}")),
                            Token::Emote(emote) => plain.words(&emote.name),
                        }
                    }
                }
            }
        }
        plain
    }

    fn words(&mut self, text: &str) {
        for word in text.split(' ').filter(|w| !w.is_empty()) {
            add_word(&mut self.text, word);
        }
    }
}

const REMOVED: &str = "Message removed";

fn add_word(text: &mut String, word: &str) -> Range<usize> {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push(' ');
    }
    let start = text.len();
    text.push_str(word);
    start..text.len()
}

/// Names in other scripts also show the login, which commands need.
fn written_name(message: &Message) -> String {
    let user = &message.user;
    let name = if user.name.eq_ignore_ascii_case(&user.login) {
        user.name.clone()
    } else {
        format!("{}\u{a0}({})", user.name, user.login)
    };
    if message.kind == Kind::Action { name } else { format!("{name}:") }
}

/// The word around a place in a text, or the signs there if it is none.
pub fn word_at(text: &str, at: usize) -> Range<usize> {
    let kind = |c: char| if c.is_whitespace() { 0 } else { 1 + u8::from(is_word(c)) };
    let at = text.floor_char_boundary(at);
    let (before, after) = text.split_at(at);
    let sides = [before.chars().next_back(), after.chars().next()];
    // The place is between two letters, so the better one of them counts.
    let wanted = sides.into_iter().flatten().map(kind).max().unwrap_or(0);
    let same = |c: &char| kind(*c) == wanted;
    let left: usize = before.chars().rev().take_while(same).map(char::len_utf8).sum();
    let right: usize = after.chars().take_while(same).map(char::len_utf8).sum();
    at - left..at + right
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// How much of a message shows.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    All,
    /// Only that something was removed.
    Removed,
    Nothing,
}

pub struct Layout {
    width: Pixels,
    style: u64,
    /// Set when an emote's shape was still unknown: the revision it was built at.
    guessed: Option<u64>,
    shown: Shown,
    pub height: Pixels,
    pieces: Vec<Piece>,
    /// Top and height.
    lines: Vec<(Pixels, Pixels)>,
}

impl Layout {
    /// The place in the row's text that is closest to a point.
    pub fn place(&self, at: Point<Pixels>) -> usize {
        let all = || self.pieces.iter().filter_map(|p| Some((p, p.span.clone()?)));
        let below = |line: usize| at.y < self.lines[line].0 + self.lines[line].1;
        let line = all().map(|(p, _)| p.line).find(|line| below(*line));
        let Some(line) = line.or_else(|| all().next_back().map(|(p, _)| p.line)) else { return 0 };
        let mut place = None;
        for (piece, span) in all().filter(|(p, _)| p.line == line) {
            let x = at.x - piece.at.x;
            place.get_or_insert(span.start);
            if x >= piece.width {
                place = Some(span.end);
            } else if x > px(0.) {
                place = Some(match &piece.kind {
                    Kind_::Text(text) => span.start + text.closest_index_for_x(x),
                    _ if x < piece.width / 2. => span.start,
                    _ => span.end,
                });
            }
        }
        place.unwrap_or(0)
    }

    fn selectable(&self, at: Point<Pixels>) -> bool {
        let inside = |p: &Piece| Bounds::new(p.at, size(p.width, p.height)).contains(&at);
        self.pieces.iter().any(|p| p.span.is_some() && inside(p))
    }

    /// The areas behind a part of the row's text, one for each line.
    fn behind(&self, part: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut areas: Vec<(usize, Pixels, Pixels)> = Vec::new();
        for piece in &self.pieces {
            let Some(span) = &piece.span else { continue };
            let (from, to) = (part.start.max(span.start), part.end.min(span.end));
            if from >= to {
                continue;
            }
            let (left, right) = match &piece.kind {
                Kind_::Text(text) => {
                    let right = if to == span.end {
                        piece.width
                    } else {
                        text.x_for_index(to - span.start)
                    };
                    (text.x_for_index(from - span.start), right)
                }
                _ => (px(0.), piece.width),
            };
            let (left, right) = (piece.at.x + left, piece.at.x + right);
            match areas.last_mut() {
                Some(area) if area.0 == piece.line => area.2 = area.2.max(right),
                _ => areas.push((piece.line, left, right)),
            }
        }
        let area = |(line, left, right): (usize, Pixels, Pixels)| {
            let (top, height) = self.lines[line];
            Bounds::new(point(left, top), size(right - left, height))
        };
        areas.into_iter().map(area).collect()
    }

    pub fn hit(&self, at: Point<Pixels>) -> Option<&Hit> {
        let inside = |p: &&Piece| Bounds::new(p.at, size(p.width, p.height)).contains(&at);
        self.pieces.iter().rev().filter(inside).find_map(|p| p.hit.as_ref())
    }
}

pub struct Row {
    pub message: RefCell<Message>,
    pub deleted: Cell<bool>,
    /// Left out of the chat, but there in case the user changes their mind.
    pub hidden: Cell<bool>,
    /// Alternates, for striped backgrounds.
    pub odd: bool,
    layout: RefCell<Option<Rc<Layout>>>,
}

impl Row {
    pub fn new(message: Message, odd: bool) -> Rc<Self> {
        let layout = RefCell::default();
        let (deleted, hidden) = (Cell::new(false), Cell::new(false));
        Rc::new(Self { message: message.into(), deleted, hidden, odd, layout })
    }

    /// Frees shaped text; it is rebuilt if the row is shown again.
    pub fn forget_layout(&self) {
        self.layout.take();
    }

    pub fn apply_emotes(&self, index: &chat_core::EmoteIndex) {
        let message = &mut *self.message.borrow_mut();
        if apply_emotes(&mut message.tokens, &message.user.login, index) {
            self.forget_layout();
        }
    }

    /// Where the row was last drawn, if it still is.
    pub fn drawn(&self) -> Option<Rc<Layout>> {
        self.layout.borrow().clone()
    }

    fn shown(&self, hide_removed: bool) -> Shown {
        match (self.hidden.get(), self.deleted.get() && hide_removed) {
            (true, _) => Shown::Nothing,
            (_, true) => Shown::Removed,
            _ => Shown::All,
        }
    }

    pub fn plain(&self, hide_removed: bool) -> Plain {
        Plain::new(&self.message.borrow(), self.shown(hide_removed))
    }

    pub fn layout(
        &self,
        width: Pixels,
        style: &RowStyle,
        images: &ImageStore,
        window: &Window,
    ) -> Rc<Layout> {
        let shown = self.shown(style.hide_removed);
        if let Some(layout) = &*self.layout.borrow()
            && layout.shown == shown
            && layout.width == width
            && layout.style == style.revision
            && layout.guessed.is_none_or(|at| at == images.aspect_revision)
        {
            return layout.clone();
        }
        let layout = Rc::new(Builder::new(width, style, window).build(
            &self.message.borrow(),
            shown,
            images,
        ));
        *self.layout.borrow_mut() = Some(layout.clone());
        layout
    }
}

const PAD_X: Pixels = px(12.);

struct Builder<'a> {
    style: &'a RowStyle,
    window: &'a Window,
    width: Pixels,
    x: Pixels,
    y: Pixels,
    line_start: usize,
    pieces: Vec<Piece>,
    lines: Vec<(Pixels, Pixels)>,
    /// The same as in `Plain`.
    text: String,
    guessed: bool,
}

impl<'a> Builder<'a> {
    fn new(width: Pixels, style: &'a RowStyle, window: &'a Window) -> Self {
        Self {
            style,
            window,
            width,
            x: PAD_X,
            y: style.spacing / 2.,
            line_start: 0,
            pieces: Vec::new(),
            lines: Vec::new(),
            text: String::new(),
            guessed: false,
        }
    }

    fn shape(&self, text: &str, size: Pixels, weight: FontWeight, color: Hsla) -> Rc<ShapedLine> {
        let font = Font { weight, ..font(self.style.font.clone()) };
        let run = TextRun {
            len: text.len(),
            font,
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        Rc::new(self.window.text_system().shape_line(text.to_owned().into(), size, &[run], None))
    }

    /// Ends the current line, centering everything on it vertically.
    fn break_line(&mut self) {
        let line = &mut self.pieces[self.line_start..];
        let tallest = line.iter().map(|p| p.height).fold(self.style.text_height(), Pixels::max);
        for piece in line {
            piece.at.y = (self.y + (tallest - piece.height) / 2.).round();
        }
        self.lines.push((self.y, tallest));
        self.y += tallest;
        self.x = PAD_X;
        self.line_start = self.pieces.len();
    }

    fn place(
        &mut self,
        width: Pixels,
        height: Pixels,
        gap: Pixels,
        kind: Kind_,
        hit: Option<Hit>,
        span: Option<Range<usize>>,
    ) {
        if self.x + width > self.width - PAD_X && self.x > PAD_X {
            self.break_line();
        }
        let (at, line) = (point(self.x, px(0.)), self.lines.len());
        self.pieces.push(Piece { at, width, height, kind, hit, line, span });
        self.x += width + gap;
    }

    fn text(&mut self, text: &str, weight: FontWeight, color: Hsla, hit: Option<Hit>) {
        let (size, height) = (self.style.font_size, self.style.text_height());
        let gap = (size * 0.27).round();
        let room = self.width - PAD_X * 2.;
        for word in text.split(' ').filter(|w| !w.is_empty()) {
            let mut word = word;
            let mut span = add_word(&mut self.text, word);
            loop {
                let line = self.shape(word, size, weight, color);
                if line.width() <= room || word.chars().nth(1).is_none() {
                    let span = Some(span);
                    self.place(line.width(), height, gap, Kind_::Text(line), hit.clone(), span);
                    break;
                }
                // Longer than a whole line, such as a link or keyboard mashing.
                let mut cut = line.index_for_x(room).unwrap_or(word.len()).max(1);
                while !word.is_char_boundary(cut) {
                    cut += 1;
                }
                let (head, tail) = word.split_at(cut);
                let line = self.shape(head, size, weight, color);
                let part = Some(span.start..span.start + cut);
                self.place(line.width(), height, px(0.), Kind_::Text(line), hit.clone(), part);
                span.start += cut;
                word = tail;
                if word.is_empty() {
                    break;
                }
            }
        }
    }

    fn small(&mut self, text: &str, color: Hsla) {
        let line = self.shape(text, self.style.small(), FontWeight::NORMAL, color);
        self.place(line.width(), self.style.text_height(), px(7.), Kind_::Text(line), None, None);
    }

    fn chip(&mut self, text: &str, color: Hsla) {
        let line = self.shape(text, (self.style.font_size * 0.66).round(), FontWeight::BOLD, color);
        let height = (self.style.font_size * 1.1).round();
        self.place(line.width() + px(8.), height, px(5.), Kind_::Chip(line, color), None, None);
    }

    fn build(mut self, message: &Message, shown: Shown, images: &ImageStore) -> Layout {
        let p = &self.style.palette;
        if shown == Shown::Nothing {
            let (width, style) = (self.width, self.style.revision);
            let (height, pieces, lines) = (px(0.), Vec::new(), Vec::new());
            return Layout { width, style, guessed: None, shown, height, pieces, lines };
        }
        if shown == Shown::Removed {
            self.text(REMOVED, FontWeight::NORMAL, p.dim, None);
            self.break_line();
            return self.finish(shown, images);
        }
        if let Some(reply) = &message.reply {
            let text = format!("↪ {}: {}", reply.user, reply.text);
            self.one_line(&text, p.dim);
            self.break_line();
        }
        if let Some(system) = &message.system {
            if self.style.timestamps {
                self.small(&clock(message.at_ms), p.dim);
            }
            self.text(system, FontWeight::MEDIUM, p.dim, None);
            if !message.text.is_empty() {
                self.break_line();
            }
        }
        if message.system.is_none() || !message.text.is_empty() {
            if !self.text.is_empty() {
                self.text.push('\n');
            }
            self.chat(message, images);
        }
        self.break_line();
        debug_assert_eq!(self.text, Plain::new(message, shown).text);
        self.finish(shown, images)
    }

    fn finish(self, shown: Shown, images: &ImageStore) -> Layout {
        Layout {
            width: self.width,
            style: self.style.revision,
            guessed: self.guessed.then_some(images.aspect_revision),
            shown,
            height: self.y + self.style.spacing / 2.,
            pieces: self.pieces,
            lines: self.lines,
        }
    }

    /// Small text cut off with "…" instead of wrapping.
    fn one_line(&mut self, text: &str, color: Hsla) {
        let room = self.width - PAD_X * 2.;
        let mut line = self.shape(text, self.style.small(), FontWeight::NORMAL, color);
        if line.width() > room {
            let mut cut = line.index_for_x((room - px(14.)).max(px(0.))).unwrap_or(0);
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            let text = format!("{}…", &text[..cut]);
            line = self.shape(&text, self.style.small(), FontWeight::NORMAL, color);
        }
        self.place(line.width(), self.style.text_height(), px(0.), Kind_::Text(line), None, None);
    }

    fn chat(&mut self, message: &Message, images: &ImageStore) {
        let style = self.style;
        let p = &style.palette;
        if style.timestamps && message.system.is_none() {
            let day = |at_ms| local(at_ms, "%F");
            let old = style.one_person && day(message.at_ms) != day(chat_core::now_ms());
            let time = local(message.at_ms, if old { "%-d %b %H:%M" } else { "%H:%M" });
            self.small(&time, p.dim.opacity(0.8));
        }
        if message.first_message {
            self.chip("NEW", p.warning);
        }
        if style.badges {
            for badge in &message.badges {
                self.badge(badge);
            }
        }
        if let Some(note) = style.notes.get(&message.user.id) {
            let size = (style.font_size * 1.05).round();
            self.place(size, size, px(4.), Kind_::Note, Some(Hit::Note(note.clone())), None);
        }
        let color = readable(message.color, p);
        let action = message.kind == Kind::Action;
        if style.one_person {
            // Copying still says who it was.
            add_word(&mut self.text, &written_name(message));
        } else {
            self.text(&written_name(message), FontWeight::BOLD, color, Some(Hit::User));
        }
        let body = if action { color } else { p.text };
        for (ix, token) in message.tokens.iter().enumerate() {
            match token {
                Token::Text(text) => self.text(text, FontWeight::NORMAL, body, None),
                Token::Link(url) => {
                    self.text(url, FontWeight::NORMAL, p.accent, Some(Hit::Link(url.clone())));
                }
                Token::Mention(name) => {
                    let hit = Some(Hit::Mention(name.clone()));
                    self.text(&format!("@{name}"), FontWeight::BOLD, body, hit);
                }
                // Already part of the emote before it.
                Token::Emote(emote) if emote.effects != 0 => {
                    add_word(&mut self.text, &emote.name);
                }
                Token::Emote(emote) => {
                    let (effects, label) = effects_on(emote, &message.tokens[ix + 1..]);
                    self.emote(token, emote, effects, label, images);
                }
            }
        }
    }

    fn badge(&mut self, badge: &Badge) {
        let p = &self.style.palette;
        if let Some(art) = self.style.badge_art.get(badge) {
            let size = (self.style.font_size * 1.25).round();
            let hit = Some(Hit::Badge(art.title.clone()));
            return self.place(size, size, px(4.), Kind_::Badge(art.clone()), hit, None);
        }
        // The ones that matter most still show without their picture.
        match badge.set() {
            "broadcaster" => self.chip("HOST", p.danger),
            "moderator" | "lead_moderator" => self.chip("MOD", p.success),
            "vip" => self.chip("VIP", hsla_pink()),
            "subscriber" | "founder" => self.chip("SUB", p.dim),
            _ => {}
        }
    }

    fn emote(
        &mut self,
        token: &Token,
        emote: &Arc<Emote>,
        effects: u32,
        label: String,
        images: &ImageStore,
    ) {
        let mut height = self.style.emote_height;
        let aspect = images.aspect(emote);
        self.guessed |= aspect.is_none();
        let mut aspect = aspect.unwrap_or(1.);
        if effects & effect::GROW_X != 0 {
            aspect = (aspect * 2.).min(4.);
        }
        if effects & effect::ROTATE != 0 && aspect > 1. {
            // Otherwise it would hit what is next to it.
            height /= aspect;
        }
        let width = (height * aspect).min(self.width - PAD_X * 2.);
        let hit = Some(Hit::Emote(label));
        let kind = Kind_::Emote(emote.clone(), effects);
        let span = Some(add_word(&mut self.text, &emote.name));
        if is_overlay(token)
            && let Some(below) = self.pieces[self.line_start..].last()
            && matches!(below.kind, Kind_::Emote(..))
        {
            let at = point(below.at.x + (below.width - width) / 2., px(0.));
            let line = self.lines.len();
            self.pieces.push(Piece { at, width, height, kind, hit, line, span });
            return;
        }
        self.place(width, height, px(4.), kind, hit, span);
    }
}

/// What the effects right after an emote do together, and what to call it all,
/// such as `Kappa ffzX · Twitch`.
fn effects_on(emote: &Emote, after: &[Token]) -> (u32, String) {
    let (mut effects, mut name) = (0, emote.name.clone());
    for token in after {
        let Token::Emote(effect) = token else { break };
        if effect.effects == 0 {
            break;
        }
        // Twice does the same as once.
        if effects & effect.effects != effect.effects {
            effects |= effect.effects;
            name = format!("{name} {}", effect.name);
        }
    }
    (effects, format!("{name} · {}", emote.provider.label()))
}

/// An emote with effects.
struct Drawn {
    area: Bounds<Pixels>,
    /// How large a pixel of a normal emote is.
    unit: Pixels,
    effects: u32,
    frame: usize,
    now: Option<u64>,
}

impl Drawn {
    fn paint(
        &self,
        emote: &Emote,
        picture: &Picture,
        images: &mut ImageStore,
        window: &mut Window,
    ) {
        let pose = effects::pose(self.effects, self.now);
        let room = self.area.size;
        let shape = room.width / room.height;
        // Stretching has to be done to the pixels too, or the edges take some
        // color from whatever is beside it in the GPU's memory.
        let stretched = self.effects & effect::GROW_X != 0;
        let (image, frame, larger) = if pose.look == Default::default() && !stretched {
            (picture.image.clone(), self.frame, [1., 1.])
        } else {
            let (image, larger) = images.changed(emote, picture, self.frame, pose.look, shape);
            (image, 0, larger)
        };
        let area = size(room.width * pose.width * larger[0], room.height * pose.height * larger[1]);
        let mut middle = self.area.center() + point(self.unit * pose.x, self.unit * pose.y);
        if pose.standing {
            middle.y = self.area.bottom() - area.height / 2.;
        }
        let area = Bounds::new(middle - point(area.width / 2., area.height / 2.), area);
        let mut paint = |at: Bounds<Pixels>, image| {
            window.paint_image(area, at, Corners::default(), image, frame, false).ok();
        };
        match self.now.filter(|_| self.effects & effect::SLIDE != 0) {
            Some(now) => {
                let left = area.size.width * effects::slid(now, room.width / self.unit);
                let first = Bounds::new(area.origin - point(left, px(0.)), area.size);
                paint(first, image.clone());
                let next = first.origin + point(area.size.width, px(0.));
                paint(Bounds::new(next, area.size), image);
            }
            None => paint(area, image),
        }
    }
}

fn hsla_pink() -> Hsla {
    gpui::rgb(0xe06bb8).into()
}

pub fn clock(at_ms: i64) -> String {
    local(at_ms, "%H:%M")
}

pub fn local(at_ms: i64, format: &str) -> String {
    chrono::DateTime::from_timestamp_millis(at_ms)
        .map(|t| t.with_timezone(&chrono::Local).format(format).to_string())
        .unwrap_or_default()
}

/// What the pane showing a row wants to hear about.
pub trait RowEvents: 'static {
    fn pressed(&self, row: &Rc<Row>, hit: Option<Hit>, event: &MouseDownEvent, cx: &mut App);
    /// Where a row is on the screen.
    fn drawn(&self, row: &Rc<Row>, number: u64, bounds: Bounds<Pixels>);
    fn menu(&self, row: &Rc<Row>, at: Point<Pixels>, window: &mut Window, cx: &mut App);
    fn hovered(&self, row: &Rc<Row>, hit: Option<Hit>, at: Point<Pixels>, cx: &mut App);
    /// An animated emote was painted, so another frame is needed soon.
    fn animate(&self, cx: &mut App);
}

pub struct RowElement {
    pub row: Rc<Row>,
    pub style: Rc<RowStyle>,
    pub images: Rc<RefCell<ImageStore>>,
    pub events: Rc<dyn RowEvents>,
    /// Counts from the first message the chat ever had.
    pub number: u64,
    pub targeted: bool,
    pub hovered: bool,
    pub selected: Option<Range<usize>>,
}

impl Element for RowElement {
    type RequestLayoutState = ();
    type PrepaintState = (Rc<Layout>, Hitbox);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let (row, look, images) = (self.row.clone(), self.style.clone(), self.images.clone());
        let id = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                _ => px(400.),
            });
            size(width, row.layout(width, &look, &images.borrow(), window).height)
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
        let layout = self.row.layout(bounds.size.width, &self.style, &self.images.borrow(), window);
        (layout, window.insert_hitbox(bounds, HitboxBehavior::Normal))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        (layout, hitbox): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // The list also lays out rows just outside the viewport; skip those.
        let visible = window.content_mask().bounds;
        if bounds.top() > visible.bottom() || bounds.bottom() < visible.top() {
            return;
        }
        if layout.shown == Shown::Nothing {
            return;
        }
        self.events.drawn(&self.row, self.number, bounds);
        self.paint_background(bounds, window);
        for area in self.selected.iter().flat_map(|part| layout.behind(part)) {
            let area = Bounds::new(bounds.origin + area.origin, area.size);
            window.paint_quad(fill(area, self.style.palette.accent.opacity(0.35)));
        }
        let scale = window.scale_factor();
        let mut animated = false;
        for piece in &layout.pieces {
            let area = Bounds::new(bounds.origin + piece.at, size(piece.width, piece.height));
            match &piece.kind {
                Kind_::Text(line) => {
                    line.paint(area.origin, piece.height, TextAlign::Left, None, window, cx).ok();
                }
                Kind_::Chip(line, color) => {
                    let background = color.opacity(0.16);
                    window.paint_quad(fill(area, background).corner_radii(px(4.)));
                    let origin = area.origin + point(px(4.), px(0.));
                    line.paint(origin, piece.height, TextAlign::Left, None, window, cx).ok();
                }
                Kind_::Badge(art) => {
                    let height = (f32::from(piece.height) * scale).ceil() as u32;
                    if let Some(picture) = self.images.borrow_mut().badge(art, height) {
                        let image = picture.image.clone();
                        window.paint_image(area, area, Corners::default(), image, 0, false).ok();
                    }
                }
                Kind_::Note => {
                    let (path, turn) = ("icons/sticky-note.svg".into(), Default::default());
                    let color = self.style.palette.warning;
                    window.paint_svg(area, path, None, turn, color, cx).ok();
                }
                Kind_::Emote(emote, effects) => {
                    let height = (f32::from(piece.height) * scale).ceil() as u32;
                    let mut images = self.images.borrow_mut();
                    let Some(picture) = images.get(emote, height) else {
                        let color = self.style.palette.raised.opacity(0.6);
                        window.paint_quad(fill(area.dilate(px(-2.)), color).corner_radii(px(4.)));
                        continue;
                    };
                    let moves = match self.style.animation {
                        Animation::Always => true,
                        Animation::OnHover => self.hovered,
                        Animation::Never => false,
                    };
                    let frame = if moves { picture.frame_at(images.now()) } else { 0 };
                    animated |= moves && (picture.animated() || effects::moves(*effects));
                    if *effects != 0 {
                        let now = moves.then(|| images.now());
                        let unit = self.style.emote_height / 32.;
                        let drawn = Drawn { area, unit, effects: *effects, frame, now };
                        drawn.paint(emote, &picture, &mut images, window);
                        continue;
                    }
                    let image = picture.image.clone();
                    window.paint_image(area, area, Corners::default(), image, frame, false).ok();
                }
            }
        }
        if self.row.deleted.get() && layout.shown == Shown::All {
            window.paint_quad(fill(bounds, self.style.palette.background.opacity(0.62)));
            let text = layout.pieces.iter().filter(|p| matches!(p.kind, Kind_::Text(_)));
            for piece in text {
                let at = bounds.origin + piece.at + point(px(0.), (piece.height / 2.).round());
                let line = Bounds::new(at, size(piece.width, px(1.)));
                window.paint_quad(fill(line, self.style.palette.dim.opacity(0.7)));
            }
        }
        if animated {
            self.events.animate(cx);
        }
        self.listen(bounds, layout, hitbox, window);
    }
}

impl RowElement {
    fn paint_background(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let p = &self.style.palette;
        let message = self.row.message.borrow();
        let bar =
            |color: Hsla| fill(Bounds::new(bounds.origin, size(px(3.), bounds.size.height)), color);
        if self.style.alternate && self.row.odd {
            window.paint_quad(fill(bounds, p.surface));
        }
        if message.highlight {
            window.paint_quad(fill(bounds, p.warning.opacity(0.13)));
            window.paint_quad(bar(p.warning));
        } else if message.kind == Kind::Notice {
            window.paint_quad(fill(bounds, p.accent.opacity(0.08)));
            window.paint_quad(bar(p.accent.opacity(0.7)));
        }
        if self.targeted {
            let (border, edges) = (p.accent, gpui::Edges::all(px(1.)));
            let style = gpui::BorderStyle::Solid;
            window.paint_quad(quad(bounds, px(6.), p.accent.opacity(0.14), edges, border, style));
        }
    }

    fn listen(
        &self,
        bounds: Bounds<Pixels>,
        layout: &Rc<Layout>,
        hitbox: &Hitbox,
        window: &mut Window,
    ) {
        let origin = bounds.origin;
        let over = move |layout: &Layout, at: Point<Pixels>| layout.hit(at - origin).cloned();
        if hitbox.is_hovered(window) {
            let at = window.mouse_position();
            let style = match over(layout, at) {
                Some(Hit::Emote(_)) | None if layout.selectable(at - origin) => CursorStyle::IBeam,
                Some(Hit::Emote(_)) | None => CursorStyle::Arrow,
                _ => CursorStyle::PointingHand,
            };
            window.set_cursor_style(style, hitbox);
        }
        let (row, events, hits, area) =
            (self.row.clone(), self.events.clone(), layout.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !area.is_hovered(window) {
                return;
            }
            match event.button {
                MouseButton::Left => {
                    events.pressed(&row, over(&hits, event.position), event, cx);
                }
                MouseButton::Right => events.menu(&row, event.position, window, cx),
                _ => {}
            }
        });
        let (row, events, hits, area) =
            (self.row.clone(), self.events.clone(), layout.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && area.is_hovered(window) {
                events.hovered(&row, over(&hits, event.position), event.position, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_core::message::User;

    #[test]
    fn effects_are_named_with_their_emote() {
        let effect = |name: &str, effects| {
            let emote = Emote::new(chat_core::Provider::Ffz, name, name, "", "");
            Token::Emote(Arc::new(Emote { effects, ..emote }))
        };
        let kappa = Emote::twitch("25", "Kappa");
        let after = [effect("ffzX", 2), effect("ffzW", 8), effect("ffzX", 2), effect("LUL", 0)];
        assert_eq!(effects_on(&kappa, &after), (10, "Kappa ffzX ffzW · Twitch".into()));
        assert_eq!(effects_on(&kappa, &after[3..]), (0, "Kappa · Twitch".into()));
    }

    #[test]
    fn finds_words() {
        let text = "ann: hej på dig_1, ok?!";
        let word = |at: usize| &text[word_at(text, at)];
        let at = |part: &str| text.find(part).unwrap();
        assert_eq!((word(0), word(3)), ("ann", "ann"));
        assert_eq!((word(at("å")), word(at("dig") + 4)), ("på", "dig_1"));
        assert_eq!(word(text.len()), "?!");
        assert_eq!(word_at("", 0), 0..0);
        assert_eq!(word_at("å", 1), 0..2, "never inside a letter");
    }

    #[test]
    fn copies_what_is_shown() {
        let user = User { id: "1".into(), login: "bob".into(), name: "ボブ".into() };
        let tokens = vec![
            Token::Text("look  at".into()),
            Token::Mention("eve".into()),
            Token::Emote(Arc::new(Emote::twitch("25", "Kappa"))),
        ];
        let text = "look  at @eve Kappa".to_owned();
        let mut message = Message { user, text, tokens, ..Default::default() };
        let row = Row::new(message.clone(), false);
        let plain = row.plain(true);
        assert_eq!(plain.text, "ボブ\u{a0}(bob): look at @eve Kappa");
        assert_eq!(&plain.text[plain.name], "ボブ\u{a0}(bob):");
        row.deleted.set(true);
        assert_eq!(row.plain(true).text, REMOVED);
        assert!(row.plain(false).text.contains("Kappa"));
        row.hidden.set(true);
        assert_eq!(row.plain(false), Plain::default());
        message.system = Some("Bob subscribed".into());
        let plain = Row::new(message, false).plain(true);
        assert!(plain.text.starts_with("Bob subscribed\nボブ"));
    }
}
