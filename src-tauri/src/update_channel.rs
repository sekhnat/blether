//! What updates come from: the channels both the desktop self-updater (updates.rs) and the
//! Android update check (mobile.rs) follow. Each has a `latest.json` on GitHub.

use serde::Serialize;

pub(crate) const RELEASES_URL: &str = "https://github.com/sekhnat/blether/releases/latest/download/latest.json";
pub(crate) const MAIN_URL: &str = "https://github.com/sekhnat/blether/releases/download/latest-main/latest.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Releases,
    Main,
}

impl Channel {
    pub(crate) fn parse(s: &str) -> Option<Channel> {
        match s.trim() {
            "releases" => Some(Channel::Releases),
            "main" => Some(Channel::Main),
            _ => None,
        }
    }

    pub(crate) fn url(self) -> &'static str {
        match self {
            Channel::Releases => RELEASES_URL,
            Channel::Main => MAIN_URL,
        }
    }
}
