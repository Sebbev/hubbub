//! One chat message. Text is shaped and wrapped once per width, then reused.

use crate::emotes::Emote;
use chat_core::{Message, Token};
use gpui::{
    App, AvailableSpace, Bounds, Corners, Element, ElementId, Font, FontWeight, GlobalElementId,
    Hsla, InspectorElementId, LayoutId, Pixels, Point, ShapedLine, Style, TextAlign, TextRun,
    Window, font, point, px, relative, rgb, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

const FONT_SIZE: Pixels = px(14.);
const LINE_HEIGHT: Pixels = px(32.);
const EMOTE_HEIGHT: Pixels = px(28.);
const SPACE: Pixels = px(4.);
const PAD_X: Pixels = px(10.);

enum Piece {
    Text(ShapedLine),
    Emote(usize),
}

pub struct Layout {
    width: Pixels,
    height: Pixels,
    pieces: Vec<(Point<Pixels>, Pixels, Piece)>,
}

pub struct Row {
    message: Message,
    layout: RefCell<Option<Rc<Layout>>>,
}

impl Row {
    pub fn new(message: Message) -> Rc<Self> {
        Rc::new(Self { message, layout: RefCell::new(None) })
    }

    fn layout(&self, width: Pixels, emotes: &[Emote], window: &Window) -> Rc<Layout> {
        if let Some(layout) = &*self.layout.borrow()
            && layout.width == width
        {
            return layout.clone();
        }
        let layout = Rc::new(self.build(width, emotes, window));
        *self.layout.borrow_mut() = Some(layout.clone());
        layout
    }

    fn build(&self, width: Pixels, emotes: &[Emote], window: &Window) -> Layout {
        let right = width - PAD_X;
        let (mut x, mut y) = (PAD_X, px(0.));
        let mut pieces = Vec::new();
        let mut place = |w: Pixels, piece: Piece| {
            if x + w > right && x > PAD_X {
                x = PAD_X;
                y += LINE_HEIGHT;
            }
            pieces.push((point(x, y), w, piece));
            x += w + SPACE;
        };
        let shape = |text: &str, font: Font, color: Hsla| {
            let run = TextRun {
                len: text.len(),
                font,
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(text.to_owned().into(), FONT_SIZE, &[run], None)
        };

        let mut bold = font(".SystemUIFont");
        bold.weight = FontWeight::BOLD;
        let name =
            shape(&format!("{}:", self.message.user.name), bold, rgb(self.message.color).into());
        place(name.width(), Piece::Text(name));
        for token in &self.message.tokens {
            match token {
                Token::Text(text) | Token::Link(text) | Token::Mention(text) => {
                    for word in text.split(' ') {
                        let line = shape(word, font(".SystemUIFont"), rgb(0xe6e6ea).into());
                        place(line.width(), Piece::Text(line));
                    }
                }
                Token::Emote(emote) => {
                    let ix = emote.id.parse::<usize>().unwrap_or(0);
                    place(EMOTE_HEIGHT * emotes[ix].aspect, Piece::Emote(ix));
                }
            }
        }
        Layout { width, height: y + LINE_HEIGHT, pieces }
    }
}

pub struct RowElement {
    pub row: Rc<Row>,
    pub emotes: Rc<Vec<Emote>>,
    pub clock: Duration,
    /// Counts emotes painted this frame, for the report.
    pub painted: Rc<Cell<usize>>,
}

impl Element for RowElement {
    type RequestLayoutState = ();
    type PrepaintState = Rc<Layout>;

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
        let (row, emotes) = (self.row.clone(), self.emotes.clone());
        let id = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => width,
                _ => px(400.),
            });
            size(width, row.layout(width, &emotes, window).height)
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
    ) -> Rc<Layout> {
        self.row.layout(bounds.size.width, &self.emotes, window)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        layout: &mut Rc<Layout>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // The list also lays out rows just outside the viewport; skip those.
        let visible = window.content_mask().bounds;
        for (offset, width, piece) in &layout.pieces {
            let origin = bounds.origin + *offset;
            if origin.y > visible.bottom() || origin.y + LINE_HEIGHT < visible.top() {
                continue;
            }
            match piece {
                Piece::Text(line) => {
                    line.paint(origin, LINE_HEIGHT, TextAlign::Left, None, window, cx).ok();
                }
                Piece::Emote(ix) => {
                    let emote = &self.emotes[*ix];
                    let area = Bounds::new(
                        origin + point(px(0.), (LINE_HEIGHT - EMOTE_HEIGHT) / 2.),
                        size(*width, EMOTE_HEIGHT),
                    );
                    let frame = emote.frame_at(self.clock);
                    window
                        .paint_image(
                            area,
                            area,
                            Corners::default(),
                            emote.image.clone(),
                            frame,
                            false,
                        )
                        .ok();
                    self.painted.set(self.painted.get() + 1);
                }
            }
        }
    }
}
