//! Polls, and predictions with channel points, in the user's own channel.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoteKind {
    Poll,
    Prediction,
}

impl VoteKind {
    /// How many letters the question may have.
    pub fn title_limit(self) -> usize {
        match self {
            Self::Poll => 60,
            Self::Prediction => 45,
        }
    }

    pub fn max_choices(self) -> usize {
        match self {
            Self::Poll => 5,
            Self::Prediction => 10,
        }
    }
}

/// How many letters each choice may have.
pub const CHOICE_LIMIT: usize = 25;

/// In the order they happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VoteState {
    Open,
    /// A prediction nobody can join any more, waiting for its outcome.
    Locked,
    Over,
    /// Everyone got their points back.
    Canceled,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub title: String,
    /// Votes in a poll, points in a prediction.
    pub count: u64,
    /// How many people are behind the points. 0 in a poll.
    pub people: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vote {
    pub kind: VoteKind,
    pub id: String,
    pub title: String,
    pub choices: Vec<Choice>,
    pub state: VoteState,
    /// When voting stops by itself. 0 once it has.
    pub ends_at_ms: i64,
    /// ID of the outcome that happened, in a prediction.
    pub winner: Option<String>,
}

/// One to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewVote {
    pub kind: VoteKind,
    pub title: String,
    pub choices: Vec<String>,
    pub seconds: u32,
}

/// What to do with one that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    EndPoll,
    /// Nobody can join the prediction any more.
    Lock,
    /// Pays out to those who picked this outcome.
    Won(String),
    /// Gives everyone their points back.
    Cancel,
}

impl Ending {
    pub(crate) fn kind(&self) -> VoteKind {
        if *self == Self::EndPoll { VoteKind::Poll } else { VoteKind::Prediction }
    }
}

impl Vote {
    pub fn is_over(&self) -> bool {
        self.state >= VoteState::Over
    }

    pub fn total(&self) -> u64 {
        self.choices.iter().map(|c| c.count).sum()
    }

    /// From an answer to a request.
    pub(crate) fn from_answer(kind: VoteKind, value: &Value) -> Option<Self> {
        let state = state(value["status"].as_str()?);
        let (since, length) = match kind {
            VoteKind::Poll => ("started_at", "duration"),
            VoteKind::Prediction => ("created_at", "prediction_window"),
        };
        let length = value[length].as_i64().unwrap_or_default();
        let ends = time(&value[since]).map(|since| since + length * 1000);
        Self::parse(kind, value, state, ends)
    }

    /// From something that happened, such as `channel.poll.progress`.
    pub(crate) fn from_event(event_kind: &str, value: &Value) -> Option<Self> {
        let (kind, step) = event_kind.strip_prefix("channel.")?.split_once('.')?;
        let (kind, ends) = match kind {
            "poll" => (VoteKind::Poll, "ends_at"),
            "prediction" => (VoteKind::Prediction, "locks_at"),
            _ => return None,
        };
        let state = match step {
            "begin" | "progress" => VoteState::Open,
            "lock" => VoteState::Locked,
            "end" => state(value["status"].as_str().unwrap_or("ended")),
            _ => return None,
        };
        Self::parse(kind, value, state, time(&value[ends]))
    }

    fn parse(kind: VoteKind, value: &Value, state: VoteState, ends: Option<i64>) -> Option<Self> {
        let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
        let (list, count) = match kind {
            VoteKind::Poll => ("choices", "votes"),
            VoteKind::Prediction => ("outcomes", "channel_points"),
        };
        let choice = |value: &Value| Choice {
            id: text(value, "id"),
            title: text(value, "title"),
            count: value[count].as_u64().unwrap_or_default(),
            people: value["users"].as_u64().unwrap_or_default(),
        };
        Some(Self {
            kind,
            id: value["id"].as_str()?.to_owned(),
            title: text(value, "title"),
            choices: value[list].as_array()?.iter().map(choice).collect(),
            state,
            ends_at_ms: ends.filter(|_| state == VoteState::Open).unwrap_or_default(),
            winner: value["winning_outcome_id"].as_str().filter(|w| !w.is_empty()).map(Into::into),
        })
    }
}

/// Requests write these in capitals, and events don't.
fn state(status: &str) -> VoteState {
    match status.to_ascii_lowercase().as_str() {
        "active" => VoteState::Open,
        "locked" => VoteState::Locked,
        "canceled" => VoteState::Canceled,
        _ => VoteState::Over,
    }
}

fn time(value: &Value) -> Option<i64> {
    let time = chrono::DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
    Some(time.timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_and_events_read_the_same() {
        let choices = json!([{"id": "a", "title": "Yes", "votes": 12, "channel_points_votes": 7},
                             {"id": "b", "title": "No", "votes": 3}]);
        let answer = json!({"id": "p", "title": "Shoes?", "choices": choices, "status": "ACTIVE",
                            "duration": 60, "started_at": "2026-01-02T03:04:05.871278372Z"});
        let event = json!({"id": "p", "title": "Shoes?", "choices": choices,
                           "ends_at": "2026-01-02T03:05:05.871278372Z"});
        let poll = Vote::from_answer(VoteKind::Poll, &answer).unwrap();
        assert_eq!(Some(&poll), Vote::from_event("channel.poll.progress", &event).as_ref());
        assert_eq!((poll.total(), poll.state, poll.is_over()), (15, VoteState::Open, false));
        assert_eq!(poll.ends_at_ms % 60_000, 5_871);

        let outcomes = json!([{"id": "a", "title": "Yes", "users": 2, "channel_points": 700},
                              {"id": "b", "title": "No", "users": 1, "channel_points": 50}]);
        let mut event = json!({"id": "q", "title": "Win?", "outcomes": outcomes,
                               "locked_at": "2026-01-02T03:05:05Z"});
        let locked = Vote::from_event("channel.prediction.lock", &event).unwrap();
        assert_eq!((locked.state, locked.ends_at_ms), (VoteState::Locked, 0));
        assert_eq!((locked.choices[0].count, locked.choices[0].people), (700, 2));
        event["status"] = "resolved".into();
        event["winning_outcome_id"] = "b".into();
        let over = Vote::from_event("channel.prediction.end", &event).unwrap();
        assert_eq!((over.state, over.winner.as_deref()), (VoteState::Over, Some("b")));
        event["status"] = "canceled".into();
        let canceled = Vote::from_event("channel.prediction.end", &event).unwrap();
        assert_eq!((canceled.state, canceled.is_over()), (VoteState::Canceled, true));
        assert_eq!(Vote::from_event("channel.follow", &event), None);
    }
}
