//! Frames received on the WebSocket: request responses and pushed events.

use serde::Deserialize;
use serde_json::Value;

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
    #[serde(default)]
    pub body: Value,
}

impl RawFrame {
    pub fn is_event(&self) -> bool {
        self.code == 0 && self.event_name.is_some()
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
    pub fn from_frame(frame: RawFrame) -> Result<Event, serde_json::Error> {
        let name = frame.event_name.unwrap_or_default();
        let buffer_id = frame.buffer_id.unwrap_or(-1);
        let body = frame.body;
        let buffer = |b: Value| serde_json::from_value::<Buffer>(b).map(Box::new);
        let change = |c: BufferChange, b: Value| -> Result<Event, serde_json::Error> {
            Ok(Event::BufferChanged { change: c, buffer: buffer(b)? })
        };
        use BufferChange::*;
        Ok(match name.as_str() {
            "buffer_opened" => Event::BufferOpened(buffer(body)?),
            "buffer_type_changed" => change(TypeChanged, body)?,
            "buffer_moved" => change(Moved, body)?,
            "buffer_merged" => change(Merged, body)?,
            "buffer_unmerged" => change(Unmerged, body)?,
            "buffer_hidden" => change(Hidden, body)?,
            "buffer_unhidden" => change(Unhidden, body)?,
            "buffer_renamed" => change(Renamed, body)?,
            "buffer_title_changed" => change(TitleChanged, body)?,
            "buffer_modes_changed" => change(ModesChanged, body)?,
            "buffer_time_for_each_line_changed" => change(TimeForEachLineChanged, body)?,
            "buffer_localvar_added" => change(LocalvarAdded, body)?,
            "buffer_localvar_changed" => change(LocalvarChanged, body)?,
            "buffer_localvar_removed" => change(LocalvarRemoved, body)?,
            "buffer_cleared" => change(Cleared, body)?,
            "input_text_changed" => change(InputTextChanged, body)?,
            "input_text_cursor_moved" => change(InputCursorMoved, body)?,
            "buffer_closing" => Event::BufferClosing(buffer(body)?),
            "buffer_closed" => Event::BufferClosed { buffer_id },
            "buffer_line_added" => {
                Event::LineAdded { buffer_id, line: Box::new(serde_json::from_value(body)?) }
            }
            "buffer_line_data_changed" => {
                Event::LineDataChanged { buffer_id, line: Box::new(serde_json::from_value(body)?) }
            }
            "nicklist_group_added" => {
                Event::NickGroupAdded { buffer_id, group: Box::new(serde_json::from_value(body)?) }
            }
            "nicklist_group_changed" => {
                Event::NickGroupChanged { buffer_id, group: Box::new(serde_json::from_value(body)?) }
            }
            "nicklist_group_removing" => {
                Event::NickGroupRemoving { buffer_id, group: Box::new(serde_json::from_value(body)?) }
            }
            "nicklist_nick_added" => {
                Event::NickAdded { buffer_id, nick: Box::new(serde_json::from_value(body)?) }
            }
            "nicklist_nick_changed" => {
                Event::NickChanged { buffer_id, nick: Box::new(serde_json::from_value(body)?) }
            }
            "nicklist_nick_removing" => {
                Event::NickRemoving { buffer_id, nick: Box::new(serde_json::from_value(body)?) }
            }
            "upgrade" => Event::Upgrade,
            "upgrade_ended" => Event::UpgradeEnded,
            "quit" => Event::Quit,
            _ => Event::Unknown { name, buffer_id, body },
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
