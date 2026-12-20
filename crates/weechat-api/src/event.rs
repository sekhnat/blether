//! Frames received on the WebSocket: request responses and pushed events.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::types::{Buffer, BufferId, Line, Nick, NickGroup};

/// Raw frame as sent by the relay (both responses and events share this shape).
#[derive(Debug, Clone, Deserialize)]
pub struct RawFrame {
    pub code: i32,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub request: Option<String>,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub event_name: Option<String>,
    #[serde(default, deserialize_with = "crate::types::de_opt_id")]
    pub buffer_id: Option<BufferId>,
    #[serde(default)]
    pub body_type: Option<String>,
    /// The body as it came, read only into what it is for (see [`RawFrame::body`]): a sync's
    /// answer of megabytes is parsed once, not into a JSON tree first.
    #[serde(default)]
    pub body: Option<Box<RawValue>>,
}

impl RawFrame {
    pub fn is_event(&self) -> bool {
        self.code == 0 && self.event_name.is_some()
    }

    /// The body read as `T` (an absent body reads as `null`).
    pub fn body<T: DeserializeOwned>(&self) -> serde_json::Result<T> {
        serde_json::from_str(self.body.as_deref().map_or("null", RawValue::get))
    }

    /// The body as a JSON value (`null` if absent or unreadable).
    pub fn body_value(&self) -> Value {
        self.body().unwrap_or(Value::Null)
    }
}

/// Buffer property changes; each carries a full buffer snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferChange {
    TypeChanged,
    Moved,
    Merged,
    Unmerged,
    Hidden,
    Unhidden,
    Renamed,
    TitleChanged,
    /// A channel's modes (`+nt`), as the buffer shows them.
    ModesChanged,
    TimeForEachLineChanged,
    LocalvarAdded,
    LocalvarChanged,
    LocalvarRemoved,
    Cleared,
    InputTextChanged,
    InputCursorMoved,
}

/// A decoded event pushed by the relay after `POST /api/sync`.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    BufferOpened(Box<Buffer>),
    BufferChanged { change: BufferChange, buffer: Box<Buffer> },
    BufferClosing(Box<Buffer>),
    BufferClosed { buffer_id: BufferId },
    LineAdded { buffer_id: BufferId, line: Box<Line> },
    LineDataChanged { buffer_id: BufferId, line: Box<Line> },
    NickGroupAdded { buffer_id: BufferId, group: Box<NickGroup> },
    NickGroupChanged { buffer_id: BufferId, group: Box<NickGroup> },
    NickGroupRemoving { buffer_id: BufferId, group: Box<NickGroup> },
    NickAdded { buffer_id: BufferId, nick: Box<Nick> },
    NickChanged { buffer_id: BufferId, nick: Box<Nick> },
    NickRemoving { buffer_id: BufferId, nick: Box<Nick> },
    Upgrade,
    UpgradeEnded,
    Quit,
    /// An event this client does not know (newer relay); kept for logging.
    Unknown { name: String, buffer_id: BufferId, body: Value },
}

impl Event {
    /// Decode an event frame. Returns `Err` only if a known event has a malformed body.
    pub fn from_frame(mut frame: RawFrame) -> Result<Event, serde_json::Error> {
        let name = frame.event_name.take().unwrap_or_default();
        let buffer_id = frame.buffer_id.unwrap_or(-1);
        let buffer = || frame.body::<Buffer>().map(Box::new);
        let change = |c: BufferChange| -> Result<Event, serde_json::Error> { Ok(Event::BufferChanged { change: c, buffer: buffer()? }) };
        use BufferChange::*;
        Ok(match name.as_str() {
            "buffer_opened" => Event::BufferOpened(buffer()?),
            "buffer_type_changed" => change(TypeChanged)?,
            "buffer_moved" => change(Moved)?,
            "buffer_merged" => change(Merged)?,
            "buffer_unmerged" => change(Unmerged)?,
            "buffer_hidden" => change(Hidden)?,
            "buffer_unhidden" => change(Unhidden)?,
            "buffer_renamed" => change(Renamed)?,
            "buffer_title_changed" => change(TitleChanged)?,
            "buffer_modes_changed" => change(ModesChanged)?,
            "buffer_time_for_each_line_changed" => change(TimeForEachLineChanged)?,
            "buffer_localvar_added" => change(LocalvarAdded)?,
            "buffer_localvar_changed" => change(LocalvarChanged)?,
            "buffer_localvar_removed" => change(LocalvarRemoved)?,
            "buffer_cleared" => change(Cleared)?,
            "input_text_changed" => change(InputTextChanged)?,
            "input_text_cursor_moved" => change(InputCursorMoved)?,
            "buffer_closing" => Event::BufferClosing(buffer()?),
            "buffer_closed" => Event::BufferClosed { buffer_id },
            "buffer_line_added" => {
                Event::LineAdded { buffer_id, line: Box::new(frame.body()?) }
            }
            "buffer_line_data_changed" => {
                Event::LineDataChanged { buffer_id, line: Box::new(frame.body()?) }
            }
            "nicklist_group_added" => {
                Event::NickGroupAdded { buffer_id, group: Box::new(frame.body()?) }
            }
            "nicklist_group_changed" => {
                Event::NickGroupChanged { buffer_id, group: Box::new(frame.body()?) }
            }
            "nicklist_group_removing" => {
                Event::NickGroupRemoving { buffer_id, group: Box::new(frame.body()?) }
            }
            "nicklist_nick_added" => {
                Event::NickAdded { buffer_id, nick: Box::new(frame.body()?) }
            }
            "nicklist_nick_changed" => {
                Event::NickChanged { buffer_id, nick: Box::new(frame.body()?) }
            }
            "nicklist_nick_removing" => {
                Event::NickRemoving { buffer_id, nick: Box::new(frame.body()?) }
            }
            "upgrade" => Event::Upgrade,
            "upgrade_ended" => Event::UpgradeEnded,
            "quit" => Event::Quit,
            _ => Event::Unknown { name, buffer_id, body: frame.body_value() },
        })
    }

    /// Buffer the event applies to, if any.
    pub fn buffer_id(&self) -> Option<BufferId> {
        match self {
            Event::BufferOpened(b) | Event::BufferClosing(b) => Some(b.id),
            Event::BufferChanged { buffer, .. } => Some(buffer.id),
            Event::BufferClosed { buffer_id }
            | Event::LineAdded { buffer_id, .. }
            | Event::LineDataChanged { buffer_id, .. }
            | Event::NickGroupAdded { buffer_id, .. }
            | Event::NickGroupChanged { buffer_id, .. }
            | Event::NickGroupRemoving { buffer_id, .. }
            | Event::NickAdded { buffer_id, .. }
            | Event::NickChanged { buffer_id, .. }
            | Event::NickRemoving { buffer_id, .. } => Some(*buffer_id),
            Event::Unknown { buffer_id, .. } if *buffer_id >= 0 => Some(*buffer_id),
            _ => None,
        }
    }
}
