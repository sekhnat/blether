//! Managing the connected WeeChat (its networks, channels, options and scripts): what
//! [`crate::admin`] reads and writes, through this connection.

use serde_json::json;
use weechat_api::connection::Request;

use super::*;
use crate::admin::{self, Channel, ChannelList, Network, OptionHelp, OptionValue, ScriptAction, Scripts};

/// Where options are read and set.
const CORE: &str = "core.weechat";
/// Completions asked for in one frame.
const BATCH: usize = 200;

impl Core {
    /// The completions of several inputs on the core buffer, in order.
    pub(super) async fn completions(&self, inputs: &[String]) -> Result<Vec<Completion>, String> {
        let conn = self.connection().await?;
        let mut out = Vec::with_capacity(inputs.len());
        for chunk in inputs.chunks(BATCH) {
            let requests: Vec<Request> = chunk
                .iter()
                .map(|text| Request::post("/api/completion", json!({ "buffer_name": CORE, "command": text, "position": text.chars().count() })))
                .collect();
            for frame in conn.batch(&requests).await.map_err(|e| e.to_string())? {
                out.push(serde_json::from_value(frame.body).unwrap_or_default());
            }
        }
        Ok(out)
    }

    /// The names of WeeChat's options that start with `prefix` (every option for "").
    pub async fn option_names(&self, prefix: &str) -> Result<Vec<String>, String> {
        if prefix.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Ok(Vec::new());
        }
        let c = self.completions(&[format!("/set {prefix}")]).await?.pop().unwrap_or_default();
        if c.context.as_deref() != Some("command_arg") {
            return Ok(Vec::new());
        }
        Ok(c.list.into_iter().filter(|n| n.starts_with(prefix) && admin::check_option_name(n).is_ok()).collect())
    }

    /// Options with their values (those WeeChat does not know are left out).
    pub async fn options(&self, names: &[String]) -> Result<Vec<OptionValue>, String> {
        let names: Vec<&String> = names.iter().filter(|n| admin::check_option_name(n).is_ok()).collect();
        let inputs: Vec<String> = names.iter().map(|n| format!("/set {n} ")).collect();
        let completions = self.completions(&inputs).await?;
        Ok(names.iter().zip(completions).filter_map(|(n, c)| admin::parse_option(n, c.context.as_deref(), &c.list)).collect())
    }

    async fn option(&self, name: &str) -> Result<OptionValue, String> {
        admin::check_option_name(name)?;
        self.options(&[name.to_owned()]).await?.pop().ok_or_else(|| format!("WeeChat has no option {name}"))
    }

    /// Give an option a value (`None`: set it back to its default), save, and return it as
    /// WeeChat has it now.
    pub async fn set_option(&self, name: &str, value: Option<&str>) -> Result<OptionValue, String> {
        let option = self.option(name).await?;
        let cmd = match value {
            Some(v) => admin::set_command(&option, v)?,
            None => admin::reset_command(&option)?,
        };
        self.run_commands(CORE, &[cmd, "/save".into()]).await?;
        // The relay runs input on WeeChat's next main-loop turn: read it back after that.
        let before = option.value.clone();
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let now = self.option(name).await?;
            if now.value != before || value.is_some_and(|v| now.value.as_deref() == Some(v)) {
                return Ok(now);
            }
        }
        self.option(name).await
    }

    /// What WeeChat's help says of an option. `/help` prints in the core buffer (where it
    /// stays, as when typed), which is read back.
    pub async fn option_help(&self, name: &str) -> Result<OptionHelp, String> {
        admin::check_option_name(name)?;
        let conn = self.connection().await?;
        let core = self.state().model.find_by_name(CORE).ok_or("WeeChat's core buffer is not open")?;
        let last = conn.lines(core, -1, Colors::Strip).await.map_err(|e| e.to_string())?.last().map_or(-1, |l| l.id);
        conn.input(core, &format!("/help {name}")).await.map_err(|e| e.to_string())?;
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let lines = conn.lines(core, -40, Colors::Strip).await.map_err(|e| e.to_string())?;
            let new: Vec<String> = lines.into_iter().filter(|l| l.id > last).map(|l| l.message).collect();
            if admin::help_complete(name, &new) {
                return admin::parse_help(name, &new).ok_or_else(|| format!("no help for {name}"));
            }
        }
        Err(format!("WeeChat gave no help for {name}"))
    }

    // ---- networks ----

    /// WeeChat's IRC networks, as their options have them.
    pub async fn networks(&self) -> Result<Vec<Network>, String> {
        let names = admin::server_names(&self.option_names("irc.server.").await?);
        let mut wanted: Vec<String> = admin::NETWORK_OPTIONS.iter().map(|o| format!("irc.server_default.{o}")).collect();
        for n in &names {
            wanted.extend(admin::NETWORK_OPTIONS.iter().map(|o| format!("irc.server.{n}.{o}")));
            wanted.push(format!("logger.level.irc.{n}"));
        }
        let values: HashMap<String, Option<String>> = self.options(&wanted).await?.into_iter().map(|o| (o.name, o.value)).collect();
        let get = |key: String| values.get(&key).cloned().flatten();
        Ok(names
            .iter()
            .map(|n| {
                let logs = get(format!("logger.level.irc.{n}")).is_none_or(|l| l != "0");
                admin::network(n, |o| get(format!("irc.server.{n}.{o}")), |o| get(format!("irc.server_default.{o}")), logs)
            })
            .collect())
    }

    /// Whether WeeChat has a network by this name.
    pub async fn has_network(&self, name: &str) -> Result<bool, String> {
        Ok(admin::server_names(&self.option_names(&format!("irc.server.{name}.")).await?).iter().any(|n| n == name))
    }

    pub async fn connect_network(&self, name: &str, connect: bool) -> Result<(), String> {
        admin::check_network_name(name)?;
        let cmd = if connect { format!("/connect {name}") } else { format!("/disconnect {name}") };
        self.run_commands(CORE, &[cmd]).await
    }

    /// Remove a network, with the passwords Blether kept for it in WeeChat's secured data
    /// (`blether_<name>_pass` and `_sasl`, those `/secure del` completes).
    pub async fn remove_network(&self, name: &str) -> Result<(), String> {
        admin::check_network_name(name)?;
        let c = self.completions(&["/secure del ".into()]).await?.pop().unwrap_or_default();
        let ours = [format!("blether_{name}_pass"), format!("blether_{name}_sasl")];
        let secrets: Vec<String> =
            if c.context.as_deref() == Some("command_arg") { c.list.into_iter().filter(|s| ours.contains(s)).collect() } else { Vec::new() };
        self.run_commands(CORE, &admin::remove_network_commands(name, &secrets)?).await
    }

    // ---- channels ----

    pub async fn join_channel(&self, server: &str, channel: &str, key: Option<&str>) -> Result<(), String> {
        let cmd = admin::join_command(server, channel, key)?;
        let server_buffer = format!("irc.server.{server}");
        if !self.has_buffer(&server_buffer) {
            return Err(format!("{server} is not connected"));
        }
        self.run_commands(&server_buffer, &[cmd]).await
    }

    /// Whether a network is connected: its server buffer has a nick.
    pub fn network_connected(&self, server: &str) -> bool {
        let state = self.state();
        state.model.find_by_name(&format!("irc.server.{server}")).and_then(|id| state.model.meta(id)).is_some_and(|m| m.nick.is_some())
    }

    /// Once a network (re)connects, join those of `channels` that are not open: WeeChat joins its
    /// `autojoin` channels only when none is open (on a reconnection it rejoins those open), so
    /// channels added to a connected network would wait for the next start. Gives up after 30 s.
    pub async fn join_when_connected(&self, server: &str, channels: &[String]) {
        // The `/disconnect` sent before is seen first.
        tokio::time::sleep(Duration::from_secs(1)).await;
        for _ in 0..60 {
            if self.network_connected(server) {
                for c in channels {
                    if !self.has_buffer(&format!("irc.{server}.{c}"))
                        && let Err(e) = self.join_channel(server, c, None).await
                    {
                        tracing::warn!("joining {c} on {server}: {e}");
                    }
                }
                return;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    /// The channels of a network, from its list buffer (`/list`), which is opened when it is not
    /// (then sorted by users, biggest first) and asked again with `refresh`. Filtered by words in
    /// the name or topic.
    pub async fn channel_list(&self, server: &str, filter: &str, refresh: bool) -> Result<ChannelList, String> {
        admin::check_network_name(server)?;
        let conn = self.connection().await?;
        let list_name = format!("irc.list_{server}");
        let opened = self.state().model.find_by_name(&list_name);
        let id = match opened {
            Some(id) => {
                if refresh {
                    conn.input(id, "$").await.map_err(|e| e.to_string())?;
                }
                id
            }
            None => {
                let server_buffer = format!("irc.server.{server}");
                if self.state().model.find_by_name(&server_buffer).is_none() {
                    return Err(format!("{server} is not connected"));
                }
                conn.input_by_name(&server_buffer, "/list").await.map_err(|e| e.to_string())?;
                let mut found = None;
                for _ in 0..60 {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    found = self.state().model.find_by_name(&list_name);
                    if found.is_some() {
                        break;
                    }
                }
                let id = found.ok_or("WeeChat did not open the list of channels")?;
                conn.input(id, "s:-users").await.map_err(|e| e.to_string())?;
                id
            }
        };
        conn.input(id, &admin::list_filter(filter)).await.map_err(|e| e.to_string())?;
        // The filter is applied on WeeChat's next main-loop turn.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let buffer = conn.buffer(id, admin::CHANNELS_SHOWN as i32, false, Colors::Strip).await.map_err(|e| e.to_string())?;
        let (shown, total) = admin::parse_list_title(&buffer.title).unwrap_or((0, 0));
        let channels: Vec<Channel> = buffer.lines.unwrap_or_default().iter().filter_map(|l| admin::parse_list_line(&l.message)).collect();
        Ok(ChannelList { shown, total, loading: total == 0 && channels.is_empty(), channels })
    }

    /// Close a network's list buffer.
    pub async fn close_channel_list(&self, server: &str) -> Result<(), String> {
        admin::check_network_name(server)?;
        let list_name = format!("irc.list_{server}");
        if self.state().model.find_by_name(&list_name).is_none() {
            return Ok(());
        }
        self.run_commands(&list_name, &["q".into()]).await
    }

    // ---- scripts ----

    /// The scripts loaded and installed, and whether WeeChat may download scripts.
    pub async fn scripts(&self) -> Result<Scripts, String> {
        let conn = self.connection().await?;
        let loaded = conn.scripts().await.map_err(|e| e.to_string())?;
        self.state().scripts = Some(loaded.clone());
        let c = self.completions(&["/script remove ".into()]).await?.pop().unwrap_or_default();
        let installed = admin::installed_scripts(c.context.as_deref(), &c.list);
        let downloads = self.options(&["script.scripts.download_enabled".into()]).await?.pop().and_then(|o| o.value).as_deref() == Some("on");
        Ok(Scripts { loaded, installed, downloads })
    }

    /// The repository WeeChat installs scripts from (`script.scripts.url`).
    pub async fn scripts_url(&self) -> Result<String, String> {
        let url = self.options(&["script.scripts.url".into()]).await?.pop().and_then(|o| o.value).unwrap_or_default();
        if url.is_empty() { Err("WeeChat has no script repository (script.scripts.url)".into()) } else { Ok(url) }
    }

    pub async fn script_action(&self, action: ScriptAction, name: &str) -> Result<(), String> {
        let cmd = admin::script_command(action, name)?;
        self.state().scripts = None;
        self.run_commands(CORE, &[cmd]).await
    }

    /// Let WeeChat download scripts (`/script enable`).
    pub async fn enable_script_downloads(&self) -> Result<(), String> {
        self.run_commands(CORE, &["/script enable".into(), "/save".into()]).await
    }
}
