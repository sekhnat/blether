//! Push notifications without a constant connection (A1): a WeeChat trigger that, on each
//! highlight or private message, posts a fixed "wake" to the phone's UnifiedPush endpoint
//! (ntfy, for example). The push carries no message text: Blether wakes, connects briefly and
//! notifies what it finds. One trigger per device, `blether_push_<id>`.

/// The buffer the commands run in.
pub const CORE_BUFFER: &str = "core.weechat";

/// The trigger's name for a device id.
pub fn trigger_name(id: &str) -> Result<String, String> {
    if id.is_empty() || id.len() > 16 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(format!("“{id}” cannot name a push trigger"));
    }
    Ok(format!("blether_push_{id}"))
}

/// A new device id: 6 random hex digits.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    format!("{:06x}", h.finish() & 0xff_ffff)
}

/// An endpoint safe to put in a WeeChat command: http(s), and only characters that neither
/// end an argument or a command, nor start an evaluated `${…}` (no spaces, quotes, `;`, `$`
/// or backslashes).
pub fn valid_endpoint(url: &str) -> Result<&str, String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let ok = rest.is_some_and(|r| !r.is_empty()) && url.len() <= 512 && url.bytes().all(|b| b.is_ascii_alphanumeric() || b"._~:/?=&%+-".contains(&b));
    if ok { Ok(url) } else { Err(format!("the push address “{url}” cannot be used")) }
}

/// The command that pings the endpoint, in the background with no output.
pub fn ping_command(url: &str) -> Result<String, String> {
    Ok(format!("/exec -norc -bg curl -s -m 10 -d wake {}", valid_endpoint(url)?))
}

/// What WeeChat runs to set the trigger up (again: an older one of this device is replaced).
/// It fires for displayed lines that highlight or are private messages, not one's own, those
/// WeeChat does not notify (a query's backlog), or joins, parts, quits and nick changes. Saved
/// at once: a WeeChat that ends without saving its configuration (killed) keeps it.
pub fn setup_commands(id: &str, url: &str) -> Result<Vec<String>, String> {
    let name = trigger_name(id)?;
    let ping = ping_command(url)?;
    let conditions = "${tg_displayed} && ${tg_tags} !~ ,self_msg, && ${tg_tags} !~ ,notify_none, && ${tg_tags} !~ ,irc_(join|part|quit|nick|nick_back|chghost|account|setname), && (${tg_highlight} || ${tg_msg_pv})";
    Ok(vec![format!("/mute /trigger del {name}"), format!(r#"/trigger add {name} print "" "{conditions}" "" "{ping}""#), SAVE.to_owned()])
}

/// What WeeChat runs to remove the trigger, saved at once too.
pub fn remove_commands(id: &str) -> Result<Vec<String>, String> {
    Ok(vec![format!("/mute /trigger del {}", trigger_name(id)?), SAVE.to_owned()])
}

/// Write trigger.conf now.
const SAVE: &str = "/mute /save trigger";

#[cfg(test)]
mod tests {
    use super::*;

    const NTFY: &str = "https://ntfy.sh/upAbC123xyZ789?up=1";

    #[test]
    fn setup_adds_one_trigger_per_device() {
        let c = setup_commands("a1b2c3", NTFY).unwrap();
        assert_eq!(c[0], "/mute /trigger del blether_push_a1b2c3");
        assert_eq!(
            c[1],
            r#"/trigger add blether_push_a1b2c3 print "" "${tg_displayed} && ${tg_tags} !~ ,self_msg, && ${tg_tags} !~ ,notify_none, && ${tg_tags} !~ ,irc_(join|part|quit|nick|nick_back|chghost|account|setname), && (${tg_highlight} || ${tg_msg_pv})" "" "/exec -norc -bg curl -s -m 10 -d wake https://ntfy.sh/upAbC123xyZ789?up=1""#
        );
        assert_eq!(c[2], "/mute /save trigger");
        assert_eq!(c.len(), 3);
        assert_eq!(remove_commands("a1b2c3").unwrap(), ["/mute /trigger del blether_push_a1b2c3", "/mute /save trigger"]);
    }

    #[test]
    fn only_plain_endpoints_reach_a_command() {
        for good in [NTFY, "http://127.0.0.1:8080/upX?up=1", "https://push.example.org/a/b-c_d~e?x=1&y=%20"] {
            assert!(valid_endpoint(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "https://",
            "ftp://x/y",
            "https://x/y z",
            "https://x/\"y",
            "https://x/y;/quit",
            "https://x/${sec.data.pw}",
            "https://x/y\\n",
            "https://x/'y'",
            "https://x/y\n/quit",
        ] {
            assert!(valid_endpoint(bad).is_err(), "{bad:?}");
            assert!(setup_commands("abc", bad).is_err());
        }
    }

    #[test]
    fn ids_are_short_and_plain() {
        let id = new_id();
        assert_eq!(id.len(), 6);
        assert!(trigger_name(&id).is_ok());
        for bad in ["", "a b", "x;y", "${x}", "abcdefghijklmnopq"] {
            assert!(trigger_name(bad).is_err(), "{bad}");
        }
    }
}
