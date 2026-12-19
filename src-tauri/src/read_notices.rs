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

/// What a notification is known by, in Android and in its intents: its connection and
/// WeeChat's id of the buffer (`<id>@<profile>`). Unlike the app-wide id, it outlasts Blether's
/// process: another run may give that id to another buffer
/// ([`Ids`](crate::connections::Ids)).
pub fn notice_key(profile_id: &str, local: BufferId) -> String {
    format!("{local}@{profile_id}")
}

/// The connection and WeeChat id a [`notice_key`] names.
pub fn parse_notice_key(key: &str) -> Option<(&str, BufferId)> {
    let (local, profile) = key.split_once('@')?;
    Some((profile, local.parse().ok()?)).filter(|(p, _)| !p.is_empty())
}

/// What a change does to the notifications shown, by their keys ([`notice_key`]).
#[derive(Debug, PartialEq, Eq)]
pub enum NoticeChange {
    /// These buffers were read (or closed).
    Cancel(Vec<String>),
    /// A connection synced: of its notifications (those of an earlier run too), only these
    /// stay. Those of other connections stay too.
    KeepOnly { profile: String, keep: Vec<String> },
}

/// A connection's (`profile_id`) [`ReadNotices`], by keys: `local` gives the connection and
/// WeeChat id of an app-wide id. None if it changes nothing.
pub fn keyed(read: ReadNotices, profile_id: Option<&str>, local: impl Fn(BufferId) -> Option<(String, BufferId)>) -> Option<NoticeChange> {
    let keys = |ids: Vec<BufferId>| ids.into_iter().filter_map(&local).map(|(p, l)| notice_key(&p, l)).collect::<Vec<_>>();
    match read {
        ReadNotices::Cancel(ids) => Some(keys(ids)).filter(|k| !k.is_empty()).map(NoticeChange::Cancel),
        ReadNotices::KeepOnly(ids) => Some(NoticeChange::KeepOnly { profile: profile_id?.to_owned(), keep: keys(ids) }),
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

    fn local(g: BufferId) -> Option<(String, BufferId)> {
        (g == 1).then(|| ("b".to_owned(), 5))
    }

    #[test]
    fn a_notice_key_names_its_connection_and_weechats_buffer() {
        assert_eq!(notice_key("b", 5), "5@b");
        assert_eq!(parse_notice_key("5@b"), Some(("b", 5)));
        assert_eq!(parse_notice_key(&notice_key("we@ird/id", 7)), Some(("we@ird/id", 7)));
        // 0.25.9's keys were app-wide ids, which name no connection.
        assert_eq!(parse_notice_key("5"), None);
        assert_eq!(parse_notice_key("x@b"), None);
        assert_eq!(parse_notice_key("5@"), None);
    }

    #[test]
    fn a_read_buffer_is_cancelled_by_its_key() {
        assert_eq!(keyed(ReadNotices::Cancel(vec![1, 9]), Some("b"), local), Some(NoticeChange::Cancel(vec!["5@b".to_owned()])));
        assert_eq!(keyed(ReadNotices::Cancel(vec![9]), Some("b"), local), None);
    }

    /// The notifications shown say whose they are: a sync clears only its own connection's
    /// (and those of an earlier run of it), whatever Blether ran before.
    #[test]
    fn a_sync_keeps_only_its_own_connections_unread() {
        let read = keyed(ReadNotices::KeepOnly(vec![1, 9]), Some("b"), local);
        assert_eq!(read, Some(NoticeChange::KeepOnly { profile: "b".to_owned(), keep: vec!["5@b".to_owned()] }));
        assert_eq!(keyed(ReadNotices::KeepOnly(vec![]), None, local), None);
    }
}
