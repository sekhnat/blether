//! Managing the rest of the connected WeeChat (filters, ignores, channels, aliases, triggers,
//! plugins, secured data, the relay, proxies, its files): what [`crate::admin`] reads and
//! writes, through this connection.

use weechat_api::Line;

use super::*;
use crate::admin::{self, ChannelChange, ChannelInfo, Filter, FilterAction, Filters, Ignore, ListEntry, ListMode};

/// Where most commands are run and print.
const CORE: &str = "core.weechat";
/// The most lines of an answer read back.
const ANSWER_MAX: i32 = 1000;

impl Core {
    /// The names a command completes (`/filter del ` → the filters), empty when WeeChat
    /// completes something else there (nothing of that kind).
    pub(super) async fn completed(&self, input: &str) -> Result<Vec<String>, String> {
        let c = self.completions(&[input.to_owned()]).await?.pop().unwrap_or_default();
        Ok(if c.context.as_deref() == Some("command_arg") { c.list } else { Vec::new() })
    }

    /// Run `cmd` in `buffer` and return the lines it adds there (colours stripped) once `done`
    /// says WeeChat's answer is all there. The lines stay in the buffer, as when typed.
    pub(super) async fn answer(&self, buffer: &str, cmd: &str, wait: Duration, done: impl Fn(&[Line]) -> bool) -> Result<Vec<Line>, String> {
        let conn = self.connection().await?;
        let id = self.state().model.find_by_name(buffer).ok_or_else(|| format!("WeeChat has no buffer {buffer}"))?;
        let last = conn.lines(id, -1, Colors::Strip).await.map_err(|e| e.to_string())?.last().map_or(-1, |l| l.id);
        conn.input(id, cmd).await.map_err(|e| e.to_string())?;
        let deadline = Instant::now() + wait;
        loop {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let lines = conn.lines(id, -ANSWER_MAX, Colors::Strip).await.map_err(|e| e.to_string())?;
            let new: Vec<Line> = lines.into_iter().filter(|l| l.id > last).collect();
            if done(&new) {
                return Ok(new);
            }
            if Instant::now() > deadline {
                return Err(format!("WeeChat did not answer {cmd}"));
            }
        }
    }

    /// The messages of the lines a command printed in the core buffer.
    async fn core_answer(&self, cmd: &str, done: impl Fn(&[String]) -> bool) -> Result<Vec<String>, String> {
        let lines = self.answer(CORE, cmd, Duration::from_secs(3), |l| done(&messages(l))).await?;
        Ok(messages(&lines))
    }

    // ---- filters ----

    pub async fn filters(&self) -> Result<Filters, String> {
        let all = self.completed("/filter del ").await?;
        let enabled = self.completed("/filter disable ").await?;
        let lines = self.core_answer("/filter list", admin::filters_complete).await?;
        Ok(admin::parse_filters(&lines, &all, &enabled))
    }

    /// Add a filter or save one edited (`old`: its name before), then apply the filters again
    /// to the lines Blether shows.
    pub async fn save_filter(&self, filter: &Filter, old: Option<&str>) -> Result<(), String> {
        self.run_commands(CORE, &admin::filter_save_commands(filter, old)?).await?;
        self.refilter().await
    }

    pub async fn filter_action(&self, action: FilterAction, name: &str) -> Result<(), String> {
        self.run_commands(CORE, &admin::filter_action_commands(action, name)?).await?;
        self.refilter().await
    }

    /// Turn filtering on or off (every filter, as `/filter toggle`).
    pub async fn set_filtering(&self, on: bool) -> Result<(), String> {
        let cmd = if on { "/filter enable" } else { "/filter disable" };
        self.run_commands(CORE, &[cmd.into(), "/save weechat".into()]).await?;
        self.refilter().await
    }

    // ---- ignores ----

    pub async fn ignores(&self) -> Result<Vec<Ignore>, String> {
        Ok(admin::parse_ignores(&self.core_answer("/ignore list", admin::ignores_complete).await?))
    }

    pub async fn add_ignore(&self, mask: &str, server: Option<&str>, channel: Option<&str>) -> Result<(), String> {
        self.run_commands(CORE, &[admin::ignore_add_command(mask, server, channel)?, "/save irc".into()]).await
    }

    /// Delete an ignore: found again by its mask, network and channel (its number changes when
    /// one before it goes).
    pub async fn delete_ignore(&self, ignore: &Ignore) -> Result<(), String> {
        let now = self.ignores().await?;
        let found = now
            .iter()
            .find(|i| i.mask == ignore.mask && i.server == ignore.server && i.channel == ignore.channel)
            .ok_or("WeeChat no longer has this ignore")?;
        self.run_commands(CORE, &[format!("/ignore del {}", found.number), "/save irc".into()]).await
    }

    // ---- channels ----

    /// The buffer of a channel WeeChat is in.
    fn channel_buffer(&self, server: &str, channel: &str) -> Result<(String, BufferId), String> {
        admin::check_network_name(server)?;
        admin::check_channel(channel)?;
        let name = format!("irc.{server}.{channel}");
        let id = self.state().model.find_by_name(&name).ok_or_else(|| format!("You are not in {channel} on {server}"))?;
        Ok((name, id))
    }

    /// A channel's topic and modes (as WeeChat has them), its key and limit (asked of the server
    /// with `/mode`, given up after a few seconds), and whether the network joins it.
    pub async fn channel_info(&self, server: &str, channel: &str) -> Result<ChannelInfo, String> {
        let (name, id) = self.channel_buffer(server, channel)?;
        let (topic, modes) = {
            let state = self.state();
            let meta = state.model.meta(id).ok_or("the channel's buffer is gone")?;
            (meta.title.iter().map(|s| s.text.as_str()).collect::<String>(), meta.modes.trim_start_matches('+').split_whitespace().next().unwrap_or("").to_owned())
        };
        let mut info = ChannelInfo { server: server.into(), channel: channel.into(), topic, modes, ..Default::default() };
        let has_324 = |l: &[Line]| l.iter().any(|l| l.tags.iter().any(|t| t == "irc_324"));
        if let Ok(lines) = self.answer(&name, "/mode", Duration::from_secs(4), has_324).await
            && let Some((modes, key, limit)) = lines.iter().rev().find(|l| l.tags.iter().any(|t| t == "irc_324")).and_then(|l| admin::parse_mode_reply(&l.message))
        {
            (info.modes, info.key, info.limit) = (modes, key, limit);
        }
        let autojoin = self.options(&[format!("irc.server.{server}.autojoin")]).await?.pop().and_then(|o| o.value).unwrap_or_default();
        info.autojoin = admin::in_autojoin(&autojoin, channel);
        Ok(info)
    }

    /// A list of a channel (bans, exceptions or invite exceptions), asked of the server. WeeChat
    /// sends one message to the server every few seconds at most (`anti_flood`): this can wait.
    pub async fn channel_mode_list(&self, server: &str, channel: &str, mode: ListMode) -> Result<Vec<ListEntry>, String> {
        let (name, _) = self.channel_buffer(server, channel)?;
        let (entry, end) = mode.tags();
        let tagged = |l: &Line, tag: &str| l.tags.iter().any(|t| t == tag);
        let lines = self.answer(&name, &format!("/mode +{}", mode.letter()), Duration::from_secs(20), |l| l.iter().any(|l| tagged(l, end))).await?;
        Ok(lines.iter().filter(|l| tagged(l, entry)).filter_map(|l| admin::parse_list_entry(&l.message)).collect())
    }

    pub async fn change_channel(&self, server: &str, channel: &str, change: &ChannelChange, key: Option<&str>) -> Result<(), String> {
        let (name, _) = self.channel_buffer(server, channel)?;
        self.run_commands(&name, &admin::channel_commands(server, channel, change, key)?).await
    }

    /// WeeChat applies a change on its next main-loop turn and tells clients nothing.
    async fn refilter(&self) -> Result<(), String> {
        tokio::time::sleep(Duration::from_millis(150)).await;
        self.refresh_filters().await
    }
}

fn messages(lines: &[Line]) -> Vec<String> {
    lines.iter().map(|l| l.message.clone()).collect()
}
