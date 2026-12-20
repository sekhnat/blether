//! Managing the rest of the connected WeeChat (filters, ignores, channels, aliases, triggers,
//! plugins, secured data, the relay, proxies, its files): what [`crate::admin`] reads and
//! writes, through this connection.

use weechat_api::{Colors, Line};

use super::reply::messages;

/// The turn Blether's changes to the ignores take (not a buffer: the list is WeeChat's).
const IGNORES: &str = "/ignore";

use super::*;
use crate::admin::{
    self, AccountAction, Alias, ChannelChange, ChannelInfo, Filter, FilterAction, Filters, Ignore, ListEntry, ListMode, NewRelayPort, OurRelay,
    PluginAction, Plugins, Proxies, ProxyForm, Relay, SecuredData, SignInResult, Trigger, TriggerAction, Triggers,
};

/// How long NickServ is given to answer.
const NICKSERV_WAIT: Duration = Duration::from_secs(6);
/// How long WeeChat's `/secure` buffer is given to open, show its lines, and close.
const SECURE_BUFFER_WAIT: Duration = Duration::from_secs(2);
/// Once NickServ has answered, how long without another line ends its answer.
const NICKSERV_QUIET: Duration = Duration::from_millis(500);

impl Core {
    /// The names a command completes (`/filter del ` → the filters), empty when WeeChat
    /// completes something else there (nothing of that kind).
    pub(super) async fn completed(&self, input: &str) -> Result<Vec<String>, String> {
        let c = self.completions(&[input.to_owned()]).await?.pop().unwrap_or_default();
        Ok(if c.context.as_deref() == Some("command_arg") { c.list } else { Vec::new() })
    }

    /// The messages of the lines a command printed in the core buffer.
    async fn core_answer(&self, cmd: &str, done: impl Fn(&[String]) -> bool) -> Result<Vec<String>, String> {
        let lines = self.run_for_reply(CORE, cmd, Duration::from_secs(3), |l| done(&messages(l))).await?;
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
        let add = admin::ignore_add_command(mask, server, channel)?;
        let _turn = self.reply_turn(IGNORES).await;
        let before = self.ignores().await?.len();
        self.run_commands(CORE, &[add, "/save irc".into()]).await?;
        // The relay runs input on WeeChat's next main-loop turn: back once it is in the list,
        // so that an ignore added next comes after it, and the list asked for next has it.
        for _ in 0..20 {
            if self.ignores().await?.len() > before {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }

    /// Delete an ignore: found again by its mask, network and channel just before, as WeeChat
    /// deletes one only by its number, which changes when one before it goes. Blether's own
    /// changes wait for each other; one made elsewhere meanwhile is told, not hidden.
    pub async fn delete_ignore(&self, ignore: &Ignore) -> Result<(), String> {
        let same = |i: &Ignore| i.mask == ignore.mask && i.server == ignore.server && i.channel == ignore.channel;
        let _turn = self.reply_turn(IGNORES).await;
        let now = self.ignores().await?;
        let found = now.iter().find(|i| same(i)).ok_or("WeeChat no longer has this ignore")?;
        self.run_commands(CORE, &[format!("/ignore del {}", found.number), "/save irc".into()]).await?;
        // Back once it is gone, so that the numbers read by the next deletion are WeeChat's.
        for _ in 0..20 {
            let after = self.ignores().await?;
            if !after.iter().any(same) {
                return Ok(());
            }
            if after.len() < now.len() {
                return Err("WeeChat's ignores changed meanwhile, and another one was removed: look at the list again".into());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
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
            (
                meta.title.iter().map(|s| s.text.as_str()).collect::<String>(),
                meta.modes.trim_start_matches('+').split_whitespace().next().unwrap_or("").to_owned(),
            )
        };
        let mut info = ChannelInfo { server: server.into(), channel: channel.into(), topic, modes, ..Default::default() };
        let has_324 = |l: &[Line]| l.iter().any(|l| l.tags.iter().any(|t| t == "irc_324"));
        let params = admin::param_modes(self.chanmodes(server).await.as_deref());
        if let Ok(lines) = self.run_for_reply(&name, "/mode", Duration::from_secs(4), has_324).await
            && let Some((modes, key, limit)) =
                lines.iter().rev().find(|l| l.tags.iter().any(|t| t == "irc_324")).and_then(|l| admin::parse_mode_reply(&l.message, &params))
        {
            (info.modes, info.key, info.limit) = (modes, key, limit);
        }
        let autojoin = self.options(&[format!("irc.server.{server}.autojoin")]).await?.pop().and_then(|o| o.value).unwrap_or_default();
        info.autojoin = admin::in_autojoin(&autojoin, channel);
        Ok(info)
    }

    /// The server's `CHANMODES`, from the newest of its 005 lines in its buffer's last lines
    /// (`None` if they are gone).
    async fn chanmodes(&self, server: &str) -> Option<String> {
        let id = self.state().model.find_by_name(&format!("irc.server.{server}"))?;
        let conn = self.connection().await.ok()?;
        let lines = conn.lines(id, -2000, Colors::Strip).await.ok()?;
        lines.iter().rev().filter(|l| l.tags.iter().any(|t| t == "irc_005")).find_map(|l| admin::chanmodes_of(&l.message).map(str::to_owned))
    }

    /// A list of a channel (bans, exceptions or invite exceptions), asked of the server. WeeChat
    /// sends one message to the server every few seconds at most (`anti_flood`): this can wait.
    pub async fn channel_mode_list(&self, server: &str, channel: &str, mode: ListMode) -> Result<Vec<ListEntry>, String> {
        let (name, _) = self.channel_buffer(server, channel)?;
        let (entry, end) = mode.tags();
        let tagged = |l: &Line, tag: &str| l.tags.iter().any(|t| t == tag);
        let lines =
            self.run_for_reply(&name, &format!("/mode +{}", mode.letter()), Duration::from_secs(20), |l| l.iter().any(|l| tagged(l, end))).await?;
        Ok(lines.iter().filter(|l| tagged(l, entry)).filter_map(|l| admin::parse_list_entry(&l.message)).collect())
    }

    pub async fn change_channel(&self, server: &str, channel: &str, change: &ChannelChange, key: Option<&str>) -> Result<(), String> {
        let (name, _) = self.channel_buffer(server, channel)?;
        self.run_commands(&name, &admin::channel_commands(server, channel, change, key)?).await
    }

    // ---- accounts ----

    /// The lines added to buffers since `since` (their newest line id when it was taken), as
    /// tags and message.
    async fn lines_since(&self, since: &[(BufferId, i64)]) -> Result<Vec<(Vec<String>, String)>, String> {
        let conn = self.connection().await?;
        let mut out = Vec::new();
        for (id, last) in since {
            let Ok(lines) = conn.lines(*id, -200, Colors::Strip).await else { continue };
            out.extend(lines.into_iter().filter(|l| l.id > *last).map(|l| (l.tags, l.message)));
        }
        Ok(out)
    }

    /// The newest line id of each buffer (-1 for an empty one).
    async fn newest_lines(&self, ids: &[BufferId]) -> Result<Vec<(BufferId, i64)>, String> {
        let conn = self.connection().await?;
        let mut out = Vec::new();
        for id in ids {
            let last = conn.lines(*id, -1, Colors::Strip).await.map_err(|e| e.to_string())?.last().map_or(-1, |l| l.id);
            out.push((*id, last));
        }
        Ok(out)
    }

    /// The server buffer of a network and its private buffer with NickServ, if open.
    fn nickserv_buffers(&self, server: &str) -> Vec<BufferId> {
        let state = self.state();
        let names = [format!("irc.server.{server}"), format!("irc.{server}.nickserv")];
        state
            .model
            .buffer_ids()
            .into_iter()
            .filter(|id| state.model.meta(*id).is_some_and(|m| names.iter().any(|n| m.name.eq_ignore_ascii_case(n))))
            .collect()
    }

    /// Ask NickServ, on a connected network, and return what it answers within a few seconds (in
    /// the server buffer, or the private buffer with NickServ, which WeeChat may open for it).
    pub async fn account_action(&self, server: &str, action: &AccountAction) -> Result<SignInResult, String> {
        admin::check_network_name(server)?;
        let cmd = admin::account_command(action)?;
        if !self.network_connected(server) {
            return Err(format!("{server} is not connected"));
        }
        let server_buffer = format!("irc.server.{server}");
        let _turn = self.reply_turn(&server_buffer).await;
        let mut events = self.buffer_events();
        let mut since = self.newest_lines(&self.nickserv_buffers(server)).await?;
        self.run_commands(&server_buffer, &[cmd]).await?;
        let from_nickserv = |tags: &Vec<String>| tags.iter().any(|t| t.eq_ignore_ascii_case("nick_nickserv"));
        let mut messages = Vec::new();
        let deadline = Instant::now() + NICKSERV_WAIT;
        loop {
            // NickServ often answers in several lines: once it has, until it is quiet a moment.
            let quiet = if messages.is_empty() { deadline } else { deadline.min(Instant::now() + NICKSERV_QUIET) };
            let count = messages.len();
            loop {
                events.wait(|id| self.nickserv_buffers(server).contains(&id), quiet).await;
                // A buffer opened since: all its lines are new.
                for id in self.nickserv_buffers(server) {
                    if !since.iter().any(|(b, _)| *b == id) {
                        since.push((id, -1));
                    }
                }
                messages = self.lines_since(&since).await?.into_iter().filter(|(t, _)| from_nickserv(t)).map(|(_, m)| m).collect();
                if messages.len() != count || Instant::now() >= quiet {
                    break;
                }
            }
            if Instant::now() >= deadline || (!messages.is_empty() && messages.len() == count) {
                return Ok(SignInResult { ok: None, messages });
            }
        }
    }

    /// Reconnect a network and tell how its sign-in went (SASL's answer), waiting up to 30 s.
    pub async fn test_sign_in(&self, server: &str) -> Result<SignInResult, String> {
        admin::check_network_name(server)?;
        let server_buffer = format!("irc.server.{server}");
        let id = self.state().model.find_by_name(&server_buffer).ok_or_else(|| format!("{server} has no buffer: connect it first"))?;
        let _turn = self.reply_turn(&server_buffer).await;
        let mut events = self.buffer_events();
        let since = self.newest_lines(&[id]).await?;
        let cmd = if self.network_connected(server) { format!("/reconnect {server}") } else { format!("/connect {server}") };
        self.run_commands(CORE, &[cmd]).await?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            events.wait(|b| b == id, deadline).await;
            let lines = self.lines_since(&since).await?;
            if admin::sign_in_over(&lines) || Instant::now() > deadline {
                return Ok(admin::sasl_result(&lines));
            }
        }
    }

    /// Reconnect every network.
    pub async fn reconnect_all(&self) -> Result<(), String> {
        self.run_commands(CORE, &["/reconnect -all".into()]).await
    }

    // ---- aliases ----

    /// The values of the options that start with `prefix`.
    async fn options_under(&self, prefix: &str) -> Result<Vec<(String, Option<String>)>, String> {
        let names = self.option_names(prefix).await?;
        Ok(self.options(&names).await?.into_iter().map(|o| (o.name, o.value)).collect())
    }

    pub async fn aliases(&self) -> Result<Vec<Alias>, String> {
        let commands = self.options_under("alias.cmd.").await?;
        let completions = self.options_under("alias.completion.").await?;
        Ok(admin::aliases(&commands, &completions))
    }

    /// Add an alias, or save one edited (`old`: its name before).
    pub async fn save_alias(&self, alias: &Alias, old: Option<&str>) -> Result<(), String> {
        self.run_commands(CORE, &admin::alias_save_commands(alias, old)?).await
    }

    pub async fn delete_alias(&self, name: &str) -> Result<(), String> {
        self.run_commands(CORE, &admin::alias_delete_commands(name)?).await
    }

    /// Add WeeChat's default aliases that are missing (`/alias missing`).
    pub async fn restore_aliases(&self) -> Result<(), String> {
        self.run_commands(CORE, &["/alias missing".into(), "/save alias".into()]).await
    }

    // ---- triggers ----

    /// The triggers, and the names of WeeChat's default ones (to restore).
    pub async fn triggers(&self) -> Result<Triggers, String> {
        let triggers = admin::triggers(&self.options_under("trigger.trigger.").await?);
        let defaults = self.completed("/trigger restore ").await?;
        Ok(Triggers { triggers, defaults })
    }

    /// Add a trigger (`old` none and not there yet), or save one edited (`old`: its name before).
    pub async fn save_trigger(&self, trigger: &Trigger, old: Option<&str>) -> Result<(), String> {
        let new = old.is_none();
        if new && !self.option_names(&format!("trigger.trigger.{}.", trigger.name)).await?.is_empty() {
            return Err(format!("there is a trigger {} already", trigger.name));
        }
        self.run_commands(CORE, &admin::trigger_save_commands(trigger, old, new)?).await
    }

    pub async fn trigger_action(&self, action: TriggerAction, name: &str) -> Result<(), String> {
        self.run_commands(CORE, &admin::trigger_action_commands(action, name)?).await
    }

    // ---- plugins ----

    pub async fn plugins(&self) -> Result<Plugins, String> {
        let loaded = self.completed("/plugin unload ").await?;
        let available = self.completed("/plugin load ").await?;
        let autoload = self.options(&["weechat.plugin.autoload".into()]).await?.pop().and_then(|o| o.value).unwrap_or_default();
        Ok(admin::plugins(&loaded, &available, &autoload))
    }

    pub async fn plugin_action(&self, action: PluginAction, name: &str) -> Result<(), String> {
        self.run_commands(CORE, &[admin::plugin_command(action, name)?]).await
    }

    /// Have WeeChat load a plugin when it starts, or not (`weechat.plugin.autoload`).
    pub async fn set_plugin_autoload(&self, name: &str, on: bool) -> Result<(), String> {
        admin::check_plugin_name(name)?;
        let autoload = self.plugins().await?.autoload;
        self.set_option("weechat.plugin.autoload", Some(&admin::autoload_with(&autoload, name, on))).await.map(|_| ())
    }

    // ---- secured data ----

    /// The names of the secured data, whether a passphrase is set (from WeeChat's `/secure`
    /// buffer, opened for it and closed again) and the passphrase command.
    pub async fn secured_data(&self) -> Result<SecuredData, String> {
        const BUFFER: &str = "core.secured_data";
        let names = self.completed("/secure del ").await?;
        let conn = self.connection().await?;
        // Two at once would close the buffer under each other.
        let _turn = self.reply_turn(BUFFER).await;
        let mut events = self.buffer_events();
        let was_open = self.has_buffer(BUFFER);
        if !was_open {
            self.run_commands(CORE, &["/secure".into()]).await?;
        }
        let mut passphrase = None;
        let deadline = Instant::now() + SECURE_BUFFER_WAIT;
        while Instant::now() < deadline {
            let found = self.state().model.find_by_name(BUFFER);
            // A buffer closed a moment ago (by the last call) may still be known: its lines are
            // then refused, and it is asked for again below.
            if let Some(id) = found
                && let Ok(lines) = conn.lines(id, -20, Colors::Strip).await
            {
                passphrase = admin::parse_passphrase_state(&messages(&lines));
                if passphrase.is_some() || !lines.is_empty() {
                    break;
                }
            } else if found.is_some() {
                self.run_commands(CORE, &["/secure".into()]).await?;
            }
            // Its lines, or the buffer opening (whose id is not known yet): any buffer will do.
            events.wait(|_| true, deadline).await;
        }
        if !was_open && self.has_buffer(BUFFER) {
            self.run_commands(CORE, &[format!("/buffer close {BUFFER}")]).await?;
            // Gone before the next call looks for it.
            let deadline = Instant::now() + SECURE_BUFFER_WAIT;
            while self.has_buffer(BUFFER) && Instant::now() < deadline {
                events.wait(|_| true, deadline).await;
            }
        }
        let passphrase_command = self.options(&["sec.crypt.passphrase_command".into()]).await?.pop().and_then(|o| o.value).unwrap_or_default();
        Ok(SecuredData { names: names.into_iter().filter(|n| admin::check_secured_name(n).is_ok()).collect(), passphrase, passphrase_command })
    }

    pub async fn set_secured(&self, name: &str, value: &str) -> Result<(), String> {
        self.run_commands(CORE, &[admin::secured_set_command(name, value)?]).await
    }

    pub async fn delete_secured(&self, name: &str) -> Result<(), String> {
        admin::check_secured_name(name)?;
        self.run_commands(CORE, &[format!("/secure del {name}")]).await
    }

    /// The options that use a secured data (every option's value is read: a second or so).
    pub async fn secured_usage(&self, name: &str) -> Result<Vec<String>, String> {
        admin::check_secured_name(name)?;
        Ok(admin::options_using(name, &self.options_under("").await?))
    }

    /// Set, change or remove (`None`) WeeChat's passphrase; Blether keeps it (`remember`) to give
    /// it to WeeChat when it starts encrypted, or forgets the one it kept.
    pub async fn set_passphrase(&self, passphrase: Option<&str>, remember: bool) -> Result<(), String> {
        self.run_commands(CORE, &[admin::passphrase_command(passphrase)?]).await?;
        match passphrase {
            Some(p) if remember => self.remember_passphrase(Some(p.to_owned())).await,
            _ => self.remember_passphrase(None).await,
        }
    }

    // ---- relay ----

    /// The relay's ports (`ours`: how Blether reaches it), its sign-in and the clients connected.
    pub async fn relay(&self, ours: &OurRelay) -> Result<Relay, String> {
        let mut ports = self.options_under("relay.port.").await?;
        ports.extend(self.options_under("relay.path.").await?);
        let network: HashMap<String, String> = self
            .options(&["password", "totp_secret", "allowed_ips", "tls_cert_key"].map(|o| format!("relay.network.{o}")))
            .await?
            .into_iter()
            .map(|o| (o.name, o.value.unwrap_or_default()))
            .collect();
        let get = |o: &str| network.get(&format!("relay.network.{o}")).cloned().unwrap_or_default();
        let lines = self.core_answer("/relay list", admin::relay_list_complete).await?;
        Ok(Relay {
            ports: admin::relay_ports(&ports, ours),
            password: !get("password").is_empty(),
            password_secured: admin::secured_name(&get("password")).is_some(),
            totp: !get("totp_secret").is_empty(),
            allowed_ips: get("allowed_ips"),
            tls_cert_key: get("tls_cert_key"),
            clients: admin::parse_relay_clients(&lines),
        })
    }

    pub async fn add_relay_port(&self, port: &NewRelayPort) -> Result<(), String> {
        self.run_commands(CORE, &[admin::relay_add_command(port)?, "/save relay".into()]).await
    }

    /// Remove a port; the one Blether is connected through is refused.
    pub async fn delete_relay_port(&self, name: &str, ours: &OurRelay) -> Result<(), String> {
        admin::check_relay_name(name)?;
        let relay = self.relay(ours).await?;
        admin::deletable(&relay.ports, name)?;
        self.run_commands(CORE, &[format!("/relay del {name}"), "/save relay".into()]).await
    }

    /// Set an option of `relay.network`, or the secured data it uses when it is only that
    /// (`${sec.data.relay}`), so a password kept there stays there.
    async fn set_relay_secret(&self, option: &str, value: &str) -> Result<(), String> {
        let name = format!("relay.network.{option}");
        let now = self.options(std::slice::from_ref(&name)).await?.pop().and_then(|o| o.value).unwrap_or_default();
        match admin::secured_name(&now) {
            Some(data) if !value.is_empty() => self.run_commands(CORE, &[admin::secured_set_command(data, value)?, "/save".into()]).await,
            _ => self.set_option(&name, Some(value)).await.map(|_| ()),
        }
    }

    pub async fn set_relay_password(&self, password: &str) -> Result<(), String> {
        if password.is_empty() {
            return Err("a password: the relay refuses every client without one".into());
        }
        self.set_relay_secret("password", password).await
    }

    /// Set the relay's TOTP secret, or remove it (`None`).
    pub async fn set_relay_totp(&self, secret: Option<&str>) -> Result<(), String> {
        self.set_relay_secret("totp_secret", secret.unwrap_or("")).await
    }

    /// Load the relay's TLS certificate again (`/relay tlscertkey`), after it was renewed.
    pub async fn reload_relay_certificate(&self) -> Result<(), String> {
        self.run_commands(CORE, &["/relay tlscertkey".into()]).await
    }

    // ---- proxies ----

    /// WeeChat's proxies, and the proxy of each IRC network.
    pub async fn proxies(&self) -> Result<Proxies, String> {
        let proxies = admin::proxies(&self.options_under("weechat.proxy.").await?);
        let names = admin::server_names(&self.option_names("irc.server.").await?);
        let mut wanted: Vec<String> = names.iter().map(|n| format!("irc.server.{n}.proxy")).collect();
        wanted.push("irc.server_default.proxy".into());
        let values: HashMap<String, Option<String>> = self.options(&wanted).await?.into_iter().map(|o| (o.name, o.value)).collect();
        let networks = names.iter().map(|n| (n.clone(), values.get(&format!("irc.server.{n}.proxy")).cloned().flatten())).collect();
        let default = values.get("irc.server_default.proxy").cloned().flatten().unwrap_or_default();
        Ok(Proxies { proxies, networks, default })
    }

    pub async fn save_proxy(&self, proxy: &ProxyForm) -> Result<(), String> {
        admin::check_proxy_name(&proxy.name)?;
        let new = self.option_names(&format!("weechat.proxy.{}.", proxy.name)).await?.is_empty();
        self.run_commands(CORE, &admin::proxy_save_commands(proxy, new)?).await
    }

    pub async fn delete_proxy(&self, name: &str) -> Result<(), String> {
        admin::check_proxy_name(name)?;
        let ours = self.completed("/secure del ").await?.contains(&admin::proxy_secret(name));
        self.run_commands(CORE, &admin::proxy_delete_commands(name, ours)?).await
    }

    /// Have a network connect through a proxy (`None`: as the default; empty: none). It applies
    /// when the network next connects.
    pub async fn set_network_proxy(&self, network: &str, proxy: Option<&str>) -> Result<(), String> {
        self.run_commands(CORE, &[admin::network_proxy_command(network, proxy)?, "/save irc".into()]).await
    }

    // ---- files ----

    /// Write every option to WeeChat's files (`/save`).
    pub async fn save_config(&self) -> Result<(), String> {
        self.run_commands(CORE, &["/save".into()]).await
    }

    /// Read WeeChat's files again (`/reload`): what was changed and not saved is lost.
    pub async fn reload_config(&self) -> Result<(), String> {
        self.run_commands(CORE, &["/reload".into()]).await
    }

    // ---- logs ----

    /// Set how much of a buffer WeeChat logs (0 nothing … 9 everything; `None`: as the buffers
    /// around it).
    pub async fn set_log_level(&self, buffer: &str, level: Option<u8>) -> Result<(), String> {
        self.run_commands(CORE, &[admin::log_level_command(buffer, level)?, "/save logger".into()]).await
    }

    /// WeeChat applies a change on its next main-loop turn and tells clients nothing.
    async fn refilter(&self) -> Result<(), String> {
        tokio::time::sleep(Duration::from_millis(150)).await;
        self.refresh_filters().await
    }
}
