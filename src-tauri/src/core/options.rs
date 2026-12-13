//! WeeChat options Blether shows in its own settings: read through WeeChat's completion of
//! `/set` (the relay has no call that reads an option), written with `/set`.

use super::*;

/// The words that mention the user, besides the nick (`weechat.look.highlight`).
const HIGHLIGHT: &str = "weechat.look.highlight";
/// Where the options are read and set.
const CORE: &str = "core.weechat";

impl Core {
    /// The value of a string option: `/set <option> ` completes to it first, quoted.
    async fn string_option(&self, option: &str) -> Result<String, String> {
        let conn = self.connection().await?;
        let core = self.state().model.find_by_name(CORE).ok_or("WeeChat's core buffer is not open")?;
        let text = format!("/set {option} ");
        let c = conn.completion(core, &text, Some(text.chars().count())).await.map_err(|e| e.to_string())?;
        let value = c.list.first().ok_or_else(|| format!("WeeChat does not know {option}"))?;
        Ok(unquote(value))
    }

    /// Words that mention the user (G: highlight words), as WeeChat has them.
    pub async fn highlight_words(&self) -> Result<Vec<String>, String> {
        Ok(split_words(&self.string_option(HIGHLIGHT).await?))
    }

    /// Set the words that mention the user. A word cannot hold a comma (WeeChat's separator)
    /// or a double quote.
    pub async fn set_highlight_words(&self, words: &[String]) -> Result<(), String> {
        let words: Vec<&str> = words.iter().map(|w| w.trim()).filter(|w| !w.is_empty()).collect();
        if let Some(bad) = words.iter().find(|w| w.contains([',', '"', '\\'])) {
            return Err(format!("“{bad}” cannot be a word to highlight: it has a comma, a quote or a backslash"));
        }
        self.run_commands(CORE, &[format!("/set {HIGHLIGHT} \"{}\"", words.join(","))]).await
    }
}

/// A string option's value as `/set` completes it: `"value"`, with `\"` and `\\` escaped.
fn unquote(value: &str) -> String {
    let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match (c, chars.clone().next()) {
            ('\\', Some(next @ ('"' | '\\'))) => {
                out.push(next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// The comma-separated words of an option.
fn split_words(value: &str) -> Vec<String> {
    value.split(',').map(str::trim).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_completed_by_set_are_unquoted_and_split() {
        assert_eq!(unquote("\"rust,blether\""), "rust,blether");
        assert_eq!(unquote("\"\""), "");
        assert_eq!(unquote("\"a \\\"b\\\" \\\\c\""), "a \"b\" \\c");
        assert_eq!(split_words("rust, blether ,,"), ["rust", "blether"]);
        assert!(split_words("").is_empty());
    }
}
