//! One chat message. Text is shaped and wrapped once per width, then reused.

use crate::{
    images::ImageStore,
    theme::{Palette, readable},
};
use chat_core::{
    Emote, Message, Token,
    badges::{Badge, BadgeArt, BadgeIndex},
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
    rc::Rc,
    sync::Arc,
};

/// Everything that decides how rows look. A change makes a new one.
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
}

impl RowStyle {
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
    Emote(Arc<Emote>),
    /// The badge's title.
    Badge(String),
}

enum Kind_ {
    Text(Rc<ShapedLine>),
    /// Small label on a tinted background.
    Chip(Rc<ShapedLine>, Hsla),
    Emote(Arc<Emote>),
    Badge(Arc<BadgeArt>),
}

struct Piece {
    at: Point<Pixels>,
    width: Pixels,
    height: Pixels,
    kind: Kind_,
    hit: Option<Hit>,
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
}

impl Layout {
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
        if apply_emotes(&mut self.message.borrow_mut().tokens, index) {
            self.forget_layout();
        }
    }

    pub fn layout(
        &self,
        width: Pixels,
        style: &RowStyle,
        images: &ImageStore,
        window: &Window,
    ) -> Rc<Layout> {
        let shown = match (self.hidden.get(), self.deleted.get() && style.hide_removed) {
            (true, _) => Shown::Nothing,
            (_, true) => Shown::Removed,
            _ => Shown::All,
        };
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
        self.y += tallest;
        self.x = PAD_X;
        self.line_start = self.pieces.len();
    }

    fn place(&mut self, width: Pixels, height: Pixels, gap: Pixels, kind: Kind_, hit: Option<Hit>) {
        if self.x + width > self.width - PAD_X && self.x > PAD_X {
            self.break_line();
        }
        self.pieces.push(Piece { at: point(self.x, px(0.)), width, height, kind, hit });
        self.x += width + gap;
    }

    fn text(&mut self, text: &str, weight: FontWeight, color: Hsla, hit: Option<Hit>) {
        let (size, height) = (self.style.font_size, self.style.text_height());
        let gap = (size * 0.27).round();
        let room = self.width - PAD_X * 2.;
        for word in text.split(' ').filter(|w| !w.is_empty()) {
            let mut word = word;
            loop {
                let line = self.shape(word, size, weight, color);
                if line.width() <= room || word.chars().nth(1).is_none() {
                    self.place(line.width(), height, gap, Kind_::Text(line), hit.clone());
                    break;
                }
                // Longer than a whole line, such as a link or keyboard mashing.
                let mut cut = line.index_for_x(room).unwrap_or(word.len()).max(1);
                while !word.is_char_boundary(cut) {
                    cut += 1;
                }
                let (head, tail) = word.split_at(cut);
                let line = self.shape(head, size, weight, color);
                self.place(line.width(), height, px(0.), Kind_::Text(line), hit.clone());
                word = tail;
                if word.is_empty() {
                    break;
                }
            }
        }
    }

    fn small(&mut self, text: &str, color: Hsla) {
        let line = self.shape(text, self.style.small(), FontWeight::NORMAL, color);
        self.place(line.width(), self.style.text_height(), px(7.), Kind_::Text(line), None);
    }

    fn chip(&mut self, text: &str, color: Hsla) {
        let line = self.shape(text, (self.style.font_size * 0.66).round(), FontWeight::BOLD, color);
        let height = (self.style.font_size * 1.1).round();
        self.place(line.width() + px(8.), height, px(5.), Kind_::Chip(line, color), None);
    }

    fn build(mut self, message: &Message, shown: Shown, images: &ImageStore) -> Layout {
        let p = &self.style.palette;
        if shown == Shown::Nothing {
            let (width, style) = (self.width, self.style.revision);
            let (height, pieces) = (px(0.), Vec::new());
            return Layout { width, style, guessed: None, shown, height, pieces };
        }
        if shown == Shown::Removed {
            self.text("Message removed", FontWeight::NORMAL, p.dim, None);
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
            self.chat(message, images);
        }
        self.break_line();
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
        self.place(line.width(), self.style.text_height(), px(0.), Kind_::Text(line), None);
    }

    fn chat(&mut self, message: &Message, images: &ImageStore) {
        let style = self.style;
        let p = &style.palette;
        if style.timestamps && message.system.is_none() {
            self.small(&clock(message.at_ms), p.dim.opacity(0.8));
        }
        if message.first_message {
            self.chip("NEW", p.warning);
        }
        if style.badges {
            for badge in &message.badges {
                self.badge(badge);
            }
        }
        let user = &message.user;
        let color = readable(message.color, p);
        let action = message.kind == Kind::Action;
        // Names in other scripts also show the login, which commands need.
        let name = if user.name.eq_ignore_ascii_case(&user.login) {
            user.name.clone()
        } else {
            format!("{}\u{a0}({})", user.name, user.login)
        };
        let name = if action { name } else { format!("{name}:") };
        self.text(&name, FontWeight::BOLD, color, Some(Hit::User));
        let body = if action { color } else { p.text };
        for token in &message.tokens {
            match token {
                Token::Text(text) => self.text(text, FontWeight::NORMAL, body, None),
                Token::Link(url) => {
                    self.text(url, FontWeight::NORMAL, p.accent, Some(Hit::Link(url.clone())));
                }
                Token::Mention(name) => {
                    let hit = Some(Hit::Mention(name.clone()));
                    self.text(&format!("@{name}"), FontWeight::BOLD, body, hit);
                }
                Token::Emote(emote) => self.emote(token, emote, images),
            }
        }
    }

    fn badge(&mut self, badge: &Badge) {
        let p = &self.style.palette;
        if let Some(art) = self.style.badge_art.get(badge) {
            let size = (self.style.font_size * 1.25).round();
            let hit = Some(Hit::Badge(art.title.clone()));
            return self.place(size, size, px(4.), Kind_::Badge(art.clone()), hit);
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

    fn emote(&mut self, token: &Token, emote: &Arc<Emote>, images: &ImageStore) {
        let height = self.style.emote_height;
        let aspect = images.aspect(emote);
        self.guessed |= aspect.is_none();
        let width = (height * aspect.unwrap_or(1.)).min(self.width - PAD_X * 2.);
        let hit = Some(Hit::Emote(emote.clone()));
        let kind = Kind_::Emote(emote.clone());
        if is_overlay(token)
            && let Some(below) = self.pieces[self.line_start..].last()
            && matches!(below.kind, Kind_::Emote(_))
        {
            let at = point(below.at.x + (below.width - width) / 2., px(0.));
            self.pieces.push(Piece { at, width, height, kind, hit });
            return;
        }
        self.place(width, height, px(4.), kind, hit);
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
    fn pressed(&self, row: &Rc<Row>, hit: Option<Hit>, window: &mut Window, cx: &mut App);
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
    pub targeted: bool,
    pub hovered: bool,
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
        self.paint_background(bounds, window);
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
                Kind_::Emote(emote) => {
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
                    animated |= moves && picture.animated();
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
        if hitbox.is_hovered(window)
            && over(layout, window.mouse_position()).is_some_and(|h| !matches!(h, Hit::Emote(_)))
        {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        let (row, events, hits, area) =
            (self.row.clone(), self.events.clone(), layout.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !area.is_hovered(window) {
                return;
            }
            match event.button {
                MouseButton::Left => {
                    events.pressed(&row, over(&hits, event.position), window, cx);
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
