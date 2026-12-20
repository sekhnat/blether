//! Serde types for the JSON objects of the relay api protocol.
//!
//! Field names and shapes were checked against a live WeeChat 4.10.5 relay
//! (`relay_api_version` 0.6.0). Every field is defaulted so that newer servers
//! adding or dropping fields do not break decoding.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};

/// Deserialize an integer id that WeeChat may encode as a float.
///
/// WeeChat serializes JSON with cJSON, which prints numbers with `%1.15g` when that
/// round-trips: a 16-digit id ending in `0` (e.g. `1796667440055240`) is emitted as
/// `1.79666744005524e+15`. Ids are < 2^53, so the conversion is exact.
pub fn de_id<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Num {
        I(i64),
        U(u64),
        F(f64),
    }
    match Num::deserialize(d)? {
        Num::I(i) => Ok(i),
        Num::U(u) => i64::try_from(u).map_err(serde::de::Error::custom),
        Num::F(f) if f.fract() == 0.0 && f.abs() < 9.007_199_254_740_992e15 => Ok(f as i64),
        Num::F(f) => Err(serde::de::Error::custom(format!("non-integer id {f}"))),
    }
}

/// [`de_id`] for optional ids.
pub fn de_opt_id<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    #[derive(Deserialize)]
    struct W(#[serde(deserialize_with = "de_id")] i64);
    Ok(Option::<W>::deserialize(d)?.map(|W(v)| v))
}

/// The latest date [`de_date`] gives: 9999-12-31T23:59:59Z, the last one ISO 8601's four-digit
/// years (and the page's dates) can write.
pub const LATEST_DATE: DateTime<Utc> = DateTime::from_timestamp(253_402_300_799, 0).unwrap();

/// Deserialize a date WeeChat wrote, never failing on one that is valid for WeeChat:
/// a date in year 10000 or later (an IRC server's `@time`, a script's line) is written with
/// five digits or more and becomes [`LATEST_DATE`]; anything else that is not a date (`""`
/// when the C library cannot convert the time) becomes the epoch, as a line with no date.
pub fn de_date<'de, D: Deserializer<'de>>(d: D) -> Result<DateTime<Utc>, D::Error> {
    let s = std::borrow::Cow::<str>::deserialize(d)?;
    if let Ok(date) = s.parse::<DateTime<Utc>>() {
        return Ok(date);
    }
    let year_digits = s.bytes().take_while(u8::is_ascii_digit).count();
    Ok(if year_digits > 4 && s.as_bytes().get(year_digits) == Some(&b'-') { LATEST_DATE } else { DateTime::UNIX_EPOCH })
}

/// Buffer id (stable for the lifetime of the buffer, unrelated to its number).
pub type BufferId = i64;
/// Line id: a per-buffer increasing sequence.
pub type LineId = i64;
/// Nicklist group / nick id. The root group always has id 0.
pub type NickId = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BufferType {
    #[default]
    Formatted,
    Free,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Buffer {
    #[serde(deserialize_with = "de_id")]
    pub id: BufferId,
    /// Full name, e.g. `irc.libera.#weechat` or `core.weechat`.
    pub name: String,
    pub short_name: String,
    pub number: i32,
    #[serde(rename = "type")]
    pub kind: BufferType,
    pub hidden: bool,
    pub title: String,
    pub modes: String,
    pub input_prompt: String,
    pub input: String,
    pub input_position: i32,
    pub input_multiline: bool,
    pub nicklist: bool,
    pub nicklist_case_sensitive: bool,
    pub nicklist_display_groups: bool,
    pub time_displayed: bool,
    pub local_variables: BTreeMap<String, String>,
    pub keys: Vec<BufferKey>,
    /// Id of the last line read (the read marker sits after it); -1 if none.
    #[serde(deserialize_with = "de_id")]
    pub last_read_line_id: LineId,
    /// Present only when lines were requested (`lines=N`) or in `buffer_opened`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<Line>>,
    /// Present only when nicks were requested (`nicks=true`) or in `buffer_opened`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nicklist_root: Option<NickGroup>,
}

impl Buffer {
    pub fn local_var(&self, name: &str) -> Option<&str> {
        self.local_variables.get(name).map(String::as_str)
    }
    /// `plugin` local variable (`irc`, `core`, `relay`, …).
    pub fn plugin(&self) -> Option<&str> {
        self.local_var("plugin")
    }
    /// `type` local variable (`server`, `channel`, `private`, …).
    pub fn buffer_type(&self) -> Option<&str> {
        self.local_var("type")
    }
    pub fn server(&self) -> Option<&str> {
        self.local_var("server")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(default)]
pub struct BufferKey {
    pub key: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    #[serde(deserialize_with = "de_id")]
    pub id: LineId,
    /// Line number for free-content buffers; -1 for formatted buffers.
    pub y: i32,
    #[serde(deserialize_with = "de_date")]
    pub date: DateTime<Utc>,
    #[serde(deserialize_with = "de_date")]
    pub date_printed: DateTime<Utc>,
    pub displayed: bool,
    pub highlight: bool,
    /// -1 (none), 0 low, 1 message, 2 private, 3 highlight.
    pub notify_level: i8,
    pub prefix: String,
    pub message: String,
    pub tags: Vec<String>,
}

impl Default for Line {
    fn default() -> Self {
        Self {
            id: 0,
            y: -1,
            date: DateTime::<Utc>::UNIX_EPOCH,
            date_printed: DateTime::<Utc>::UNIX_EPOCH,
            displayed: true,
            highlight: false,
            notify_level: 0,
            prefix: String::new(),
            message: String::new(),
            tags: Vec::new(),
        }
    }
}

impl Line {
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }
    /// Nick from the `nick_xxx` tag, if any.
    pub fn nick(&self) -> Option<&str> {
        self.tags.iter().find_map(|t| t.strip_prefix("nick_"))
    }
    pub fn is_self(&self) -> bool {
        self.has_tag("self_msg")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NickGroup {
    #[serde(deserialize_with = "de_id")]
    pub id: NickId,
    #[serde(deserialize_with = "de_id")]
    pub parent_group_id: NickId,
    /// Name with sort prefix, e.g. `000|o`. See [`NickGroup::display_name`].
    pub name: String,
    pub color_name: String,
    pub color: String,
    pub visible: bool,
    pub groups: Vec<NickGroup>,
    pub nicks: Vec<Nick>,
}

impl NickGroup {
    /// Group name without the `NNN|` sort prefix.
    pub fn display_name(&self) -> &str {
        match self.name.split_once('|') {
            Some((prefix, rest)) if prefix.chars().all(|c| c.is_ascii_digit()) => rest,
            _ => &self.name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Nick {
    #[serde(deserialize_with = "de_id")]
    pub id: NickId,
    #[serde(deserialize_with = "de_id")]
    pub parent_group_id: NickId,
    pub prefix: String,
    pub prefix_color_name: String,
    pub prefix_color: String,
    pub name: String,
    pub color_name: String,
    pub color: String,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotlistEntry {
    /// Highest priority: 0 low, 1 message, 2 private, 3 highlight.
    pub priority: i8,
    #[serde(deserialize_with = "de_date")]
    pub date: DateTime<Utc>,
    #[serde(deserialize_with = "de_id")]
    pub buffer_id: BufferId,
    /// Counts per priority: `[low, message, private, highlight]` (verified live).
    pub count: [u32; 4],
}

impl Default for HotlistEntry {
    fn default() -> Self {
        Self { priority: 0, date: DateTime::<Utc>::UNIX_EPOCH, buffer_id: 0, count: [0; 4] }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(default)]
pub struct Version {
    pub weechat_version: String,
    pub weechat_version_git: String,
    #[serde(deserialize_with = "de_id")]
    pub weechat_version_number: i64,
    pub relay_api_version: String,
    #[serde(deserialize_with = "de_id")]
    pub relay_api_version_number: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(default)]
pub struct Completion {
    /// `null`, `command`, `command_arg` or `auto`.
    pub context: Option<String>,
    pub base_word: String,
    /// Character position in the input where the completed word must be inserted.
    pub position_replace: i32,
    pub add_space: bool,
    pub list: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(default)]
pub struct Script {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub license: String,
}

/// Result of `POST /api/handshake`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HandshakeResponse {
    pub password_hash_algo: Option<String>,
    pub password_hash_iterations: u32,
    pub totp: bool,
}

/// How colors are encoded in strings returned by the relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Colors {
    Ansi,
    /// WeeChat internal codes; keep semantic option colors (the default for this client).
    #[default]
    Weechat,
    Strip,
}

impl Colors {
    pub fn as_str(self) -> &'static str {
        match self {
            Colors::Ansi => "ansi",
            Colors::Weechat => "weechat",
            Colors::Strip => "strip",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_encoded_as_floats_by_cjson() {
        let h: HotlistEntry =
            serde_json::from_str(r#"{"priority":1,"date":"2026-12-07T18:17:21.517676Z","buffer_id":1.79666744005524e+15,"count":[0,1,0,0]}"#)
                .unwrap();
        assert_eq!(h.buffer_id, 1_796_667_440_055_240);
        let n: Nick = serde_json::from_str(r#"{"id":1796667441521876,"parent_group_id":1.79666744151952e+15}"#).unwrap();
        assert_eq!(n.parent_group_id, 1_796_667_441_519_520);
        assert!(serde_json::from_str::<Nick>(r#"{"id":1.5}"#).is_err());
    }

    /// Dates WeeChat can write that chrono's default rejects: year 10000 or later, and `""`.
    #[test]
    fn dates_out_of_range_are_kept() {
        let line = |date: &str| {
            serde_json::from_str::<Line>(&format!(r#"{{"id":0,"date":"{date}","date_printed":"2026-12-17T19:07:39.238284Z"}}"#)).unwrap()
        };
        assert_eq!(line("10000-01-01T00:00:00.000000Z").date, LATEST_DATE);
        assert_eq!(line("31690-07-08T12:00:00.000000Z").date, LATEST_DATE);
        assert_eq!(line("").date, DateTime::UNIX_EPOCH);
        assert_eq!(line("0000-01-01T00:00:00.000000Z").date.timestamp(), -62_167_219_200);
        assert_eq!(line("2026-12-17T19:07:39.238284Z").date.timestamp_micros(), 1_797_534_459_238_284);
        assert_eq!(LATEST_DATE.to_rfc3339(), "9999-12-31T23:59:59+00:00");
        let h: HotlistEntry = serde_json::from_str(r#"{"date":"10000-01-01T00:00:00.000000Z","buffer_id":1}"#).unwrap();
        assert_eq!(h.date, LATEST_DATE);
    }
}
