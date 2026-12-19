//! Android: a highlight's notification goes once its buffer is read, in Blether, in another
//! WeeChat client or in WeeChat itself. Reading shows as the buffer's hotlist emptying.

use std::collections::BTreeMap;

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

/// What a connection's (`profile_id`) change does to the notifications shown, given the buffers
/// notified in this run and their connection (`notified`). A sync's [`ReadNotices::KeepOnly`]
/// clears only that connection's notifications when others have some: with `several`
/// connections open, those it notified and do not stay unread; with one open (another was
/// closed), every one but those it keeps and those of other connections, so that an earlier
/// run's still go.
pub fn for_connection(read: ReadNotices, profile_id: Option<&str>, several: bool, notified: &BTreeMap<BufferId, String>) -> ReadNotices {
    let ReadNotices::KeepOnly(keep) = read else { return read };
    if several {
        return ReadNotices::Cancel(notified.iter().filter(|(b, p)| Some(p.as_str()) == profile_id && !keep.contains(b)).map(|(b, _)| *b).collect());
    }
    let others: Vec<BufferId> = notified.iter().filter(|(b, p)| Some(p.as_str()) != profile_id && !keep.contains(b)).map(|(b, _)| *b).collect();
    ReadNotices::KeepOnly([keep, others].concat())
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

    fn notified() -> BTreeMap<BufferId, String> {
        BTreeMap::from([(1, "a".to_owned()), (2, "a".to_owned()), (3, "b".to_owned())])
    }

    #[test]
    fn with_several_connections_a_sync_cancels_its_own_notifications_only() {
        let read = for_connection(ReadNotices::KeepOnly(vec![2]), Some("a"), true, &notified());
        assert_eq!(read, ReadNotices::Cancel(vec![1]));
    }

    /// One connection left after another closed: its sync keeps the closed one's
    /// notifications (and still clears those of an earlier run, not listed).
    #[test]
    fn with_one_connection_left_a_sync_keeps_the_closed_ones_notifications() {
        let read = for_connection(ReadNotices::KeepOnly(vec![2]), Some("a"), false, &notified());
        assert_eq!(read, ReadNotices::KeepOnly(vec![2, 3]));
        let only_a = BTreeMap::from([(1, "a".to_owned())]);
        assert_eq!(for_connection(ReadNotices::KeepOnly(vec![2]), Some("a"), false, &only_a), ReadNotices::KeepOnly(vec![2]));
    }

    #[test]
    fn a_read_buffer_is_cancelled_whatever_the_connections() {
        assert_eq!(for_connection(ReadNotices::Cancel(vec![3]), Some("a"), false, &notified()), ReadNotices::Cancel(vec![3]));
    }
}
