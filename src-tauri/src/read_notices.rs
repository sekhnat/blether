//! Android: a highlight's notification goes once its buffer is read, in Blether, in another
//! WeeChat client or in WeeChat itself. Reading shows as the buffer's hotlist emptying.

use weechat_api::BufferId;
use weechat_model::Delta;

/// What a change does to the notifications of buffers.
#[derive(Debug, PartialEq, Eq)]
pub enum ReadNotices {
    /// These buffers were read (or closed): their notifications go.
    Cancel(Vec<BufferId>),
    /// WeeChat synced: only these buffers have anything unread; the others' notifications go.
    KeepOnly(Vec<BufferId>),
}

pub fn read_notices(delta: &Delta) -> Option<ReadNotices> {
    match delta {
        Delta::Hotlist { buffer_id, hotlist } if hotlist.is_empty() => Some(ReadNotices::Cancel(vec![*buffer_id])),
        Delta::BufferClosed { buffer_id } => Some(ReadNotices::Cancel(vec![*buffer_id])),
        // A reset without a version is a disconnect or the history shown offline: nothing was
        // read, so the notifications stay.
        Delta::Reset { buffers, version: Some(_) } => {
            Some(ReadNotices::KeepOnly(buffers.iter().filter(|b| !b.hotlist.is_empty()).map(|b| b.meta.id).collect()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use weechat_model::Hotlist;

    use super::*;

    #[test]
    fn a_buffer_read_or_closed_loses_its_notification() {
        assert_eq!(read_notices(&Delta::Hotlist { buffer_id: 7, hotlist: Hotlist::default() }), Some(ReadNotices::Cancel(vec![7])));
        assert_eq!(read_notices(&Delta::BufferClosed { buffer_id: 8 }), Some(ReadNotices::Cancel(vec![8])));
    }

    #[test]
    fn a_buffer_with_more_unread_keeps_it() {
        assert_eq!(read_notices(&Delta::Hotlist { buffer_id: 7, hotlist: Hotlist { counts: [0, 0, 1, 0] } }), None);
    }

    #[test]
    fn a_sync_keeps_only_the_unread_but_a_disconnect_keeps_all() {
        let synced = Delta::Reset { buffers: vec![], version: Some(Default::default()) };
        assert_eq!(read_notices(&synced), Some(ReadNotices::KeepOnly(vec![])));
        assert_eq!(read_notices(&Delta::Reset { buffers: vec![], version: None }), None);
    }
}
