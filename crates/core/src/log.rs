use std::collections::VecDeque;

/// Scrollback with a hard cap, so memory cannot grow with chat speed.
pub struct MessageLog<T> {
    rows: VecDeque<T>,
    cap: usize,
}

impl<T> MessageLog<T> {
    pub fn new(cap: usize) -> Self {
        Self { rows: VecDeque::with_capacity(cap + 64), cap }
    }

    /// Appends a batch and returns how many rows were dropped from the front.
    pub fn extend(&mut self, batch: impl IntoIterator<Item = T>) -> usize {
        self.rows.extend(batch);
        let excess = self.rows.len().saturating_sub(self.cap);
        self.rows.drain(..excess);
        excess
    }

    pub fn get(&self, ix: usize) -> Option<&T> {
        self.rows.get(ix)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.rows.iter()
    }

    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_from_the_front() {
        let mut log = MessageLog::new(3);
        assert_eq!(log.extend([1, 2]), 0);
        assert_eq!(log.extend([3, 4, 5]), 2);
        assert_eq!((log.len(), log.get(0), log.get(2)), (3, Some(&3), Some(&5)));
    }
}
