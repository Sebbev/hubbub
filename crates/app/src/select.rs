//! Selecting text across messages.

use crate::row::{Row, word_at};
use gpui::{Bounds, Pixels, Point, px};
use std::{ops::Range, rc::Rc};

/// How far the mouse moves before a click becomes a drag.
pub const DRAG: Pixels = px(4.);

/// A message's number, and a place in its text.
pub type Place = (u64, usize);

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    /// What was there at first: a place, a word or a whole message. Always selected.
    from: (Place, Place),
    to: Place,
}

impl Selection {
    /// Two clicks take a word and three the whole message.
    pub fn new(place: Place, clicks: usize, text: &str) -> Self {
        let part = match clicks {
            0 | 1 => place.1..place.1,
            2 => word_at(text, place.1),
            _ => 0..text.len(),
        };
        Self { from: ((place.0, part.start), (place.0, part.end)), to: (place.0, part.end) }
    }

    pub fn extend(&mut self, to: Place) {
        self.to = to;
    }

    fn ends(&self) -> (Place, Place) {
        (self.from.0.min(self.to), self.from.1.max(self.to))
    }

    pub fn is_empty(&self) -> bool {
        let (start, end) = self.ends();
        start == end
    }

    /// Which part of a message is selected. The end may be past the end of its text.
    pub fn part(&self, number: u64) -> Option<Range<usize>> {
        let (start, end) = self.ends();
        if !(start.0..=end.0).contains(&number) {
            return None;
        }
        let from = if number == start.0 { start.1 } else { 0 };
        let to = if number == end.0 { end.1 } else { usize::MAX };
        (from < to).then_some(from..to)
    }

    /// One line for each message. With more than one, all say who wrote them.
    pub fn text<'a>(
        &self,
        rows: impl Iterator<Item = (u64, &'a Rc<Row>)>,
        hide_removed: bool,
    ) -> String {
        let mut parts = Vec::new();
        for (number, row) in rows {
            let Some(part) = self.part(number) else { continue };
            let plain = row.plain(hide_removed);
            // What was selected may have been removed since.
            let to = plain.text.floor_char_boundary(part.end);
            let from = plain.text.floor_char_boundary(part.start).min(to);
            if from < to {
                parts.push((plain, from..to));
            }
        }
        let several = parts.len() > 1;
        let lines = parts.into_iter().map(|(plain, part)| {
            let text = plain.text[part.clone()].trim();
            if several && part.start >= plain.name.end && !plain.name.is_empty() {
                format!("{} {text}", &plain.text[plain.name])
            } else if several && part.start > plain.name.start {
                plain.text[plain.name.start..part.end].trim().to_owned()
            } else {
                text.to_owned()
            }
        });
        lines.collect::<Vec<_>>().join("\n").replace('\u{a0}', " ")
    }
}

/// A row as it was last drawn.
pub struct Drawn {
    pub number: u64,
    pub row: Rc<Row>,
    pub bounds: Bounds<Pixels>,
}

/// The place closest to a point, also when that is above, below or beside all rows.
pub fn place_at(drawn: &[Drawn], at: Point<Pixels>) -> Option<Place> {
    let row = drawn.iter().find(|d| at.y < d.bounds.bottom()).or(drawn.last())?;
    let layout = row.row.drawn()?;
    let mut inside = at - row.bounds.origin;
    inside.y = inside.y.max(px(0.));
    Some((row.number, layout.place(inside)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_core::{Message, message::User, tokenize};

    fn row(name: &str, text: &str) -> Rc<Row> {
        let user = User { id: "1".into(), login: name.into(), name: name.into() };
        let tokens = tokenize(text, &[], |_| None);
        Row::new(Message { user, text: text.into(), tokens, ..Default::default() }, false)
    }

    #[test]
    fn joins_messages_and_says_who_wrote_them() {
        let rows = [row("ann", "one two three"), row("bob", "four"), row("eve", "five six")];
        let copy = |selection: &Selection| {
            selection.text(rows.iter().enumerate().map(|(ix, r)| (ix as u64 + 5, r)), true)
        };
        let first = "ann: one two three";
        let mut word = Selection::new((5, 10), 2, first);
        assert_eq!(copy(&word), "two");
        word.extend((5, 5));
        assert_eq!(copy(&word), "one two", "the word stays selected when going back");
        word.extend((5, 14));
        assert_eq!(copy(&word), "two three"[..5].trim());
        word.extend((7, 9));
        assert_eq!(copy(&word), "ann: two three\nbob: four\neve: five");
        word.extend((6, 0));
        assert_eq!(copy(&word), "two three", "nothing of the second one yet");
        assert_eq!(copy(&Selection::new((5, 3), 3, first)), first);

        let mut drag = Selection::new((6, 2), 1, "");
        assert!(drag.is_empty());
        drag.extend((5, 1));
        assert_eq!(copy(&drag), "ann: one two three\nbo");
        drag.extend((2, 7));
        assert_eq!(drag.part(5), Some(0..usize::MAX), "older ones may be gone");
        rows[0].hidden.set(true);
        assert_eq!(copy(&drag), "bo");
    }
}
