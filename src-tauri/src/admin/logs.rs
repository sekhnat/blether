//! WeeChat's logs (the logger plugin): which buffers keep a log and how much of it
//! (`logger.level.<buffer>`: 0 nothing … 9 everything), and where the files are.

use std::path::{Path, PathBuf};

/// The command that sets a buffer's log level (`None`: as the buffers around it again).
pub fn log_level_command(buffer: &str, level: Option<u8>) -> Result<String, String> {
    if buffer.is_empty() {
        return Err("a buffer".into());
    }
    let option = format!("logger.level.{buffer}");
    // `logger.level.irc` has two dots: checked as if it had a third part.
    super::check_option_name(&format!("{option}.x")).map_err(|_| format!("“{buffer}” is not a buffer name"))?;
    Ok(match level {
        Some(l) if l <= 9 => format!("/set {option} {l}"),
        Some(_) => return Err("a level from 0 (nothing) to 9 (everything)".into()),
        None => format!("/unset {option}"),
    })
}

/// The log folder of a WeeChat whose home is `home` (the built-in one), from
/// `logger.file.path` (`${weechat_data_dir}/logs`, `%h/logs`, or a path); `None` when it uses
/// other variables.
pub fn log_folder(path: &str, home: &Path) -> Option<PathBuf> {
    let home = home.to_str()?;
    let p = path.replace("${weechat_data_dir}", home).replace("${weechat_config_dir}", home).replace("%h", home);
    if p.contains("${") {
        return None;
    }
    let p = match p.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
        None => PathBuf::from(p),
    };
    p.is_absolute().then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_and_folders() {
        assert_eq!(log_level_command("irc.libera.#rust", Some(3)).unwrap(), "/set logger.level.irc.libera.#rust 3");
        assert_eq!(log_level_command("irc", None).unwrap(), "/unset logger.level.irc");
        assert!(log_level_command("irc.a b", Some(1)).is_err());
        assert!(log_level_command("irc", Some(10)).is_err());
        assert!(log_level_command("", Some(1)).is_err());
        let home = Path::new("/home/a/.local/share/blether/weechat");
        assert_eq!(log_folder("${weechat_data_dir}/logs", home), Some(home.join("logs")));
        assert_eq!(log_folder("%h/logs", home), Some(home.join("logs")));
        assert_eq!(log_folder("/var/log/irc", home), Some(PathBuf::from("/var/log/irc")));
        assert_eq!(log_folder("${env:LOGS}", home), None);
        assert_eq!(log_folder("logs", home), None);
    }
}
