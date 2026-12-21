//! Secrets in the config text (the OBS password, the Home Assistant token, the hoxc PIN): left out of what
//! is shared (exports, the MCP server) and put back from the current config when such a text
//! is saved. Works on the text, so comments and layout stay as written.

use anyhow::{Context, Result};
use toml_edit::{DocumentMut, Item, TableLike};

/// `(table, key)` of every secret in the config.
const SECRETS: [(&str, &str); 3] = [("obs", "password"), ("homeassistant", "token"), ("hoxc", "pin")];

/// The comment put above a table whose secret was left out.
fn note(key: &str) -> String {
    format!("# The {key} was left out of this copy. Restoring it keeps the {key} already set.\n")
}

fn parse(text: &str) -> Result<DocumentMut> {
    text.parse::<DocumentMut>().context("the config is not valid TOML")
}

fn table<'a>(doc: &'a mut DocumentMut, name: &str) -> Option<&'a mut dyn TableLike> {
    doc.get_mut(name).and_then(Item::as_table_like_mut)
}

/// The config text without its secrets. A table that had one keeps its other keys (an empty
/// table stays, so [`fill`] knows the setting is in use) and gets a comment saying so.
pub fn redact(text: &str) -> Result<String> {
    let mut doc = parse(text)?;
    let mut changed = false;
    for (name, key) in SECRETS {
        let Some(t) = table(&mut doc, name) else { continue };
        if t.remove(key).is_none() {
            continue;
        }
        changed = true;
        if let Some(t) = doc.get_mut(name).and_then(Item::as_table_mut) {
            t.set_implicit(false);
            t.set_dotted(false);
            let prefix = t.decor().prefix().and_then(|p| p.as_str()).unwrap_or("").to_owned();
            t.decor_mut().set_prefix(format!("{prefix}{}", note(key)));
        }
    }
    Ok(if changed { doc.to_string() } else { text.to_owned() })
}

/// Put the secrets of `current` (the config being replaced) into `text` where it has the table
/// but not the secret, as [`redact`] leaves it. A secret `text` sets is kept, and a table it
/// lacks stays absent (the setting was removed).
pub fn fill(text: &str, current: &str) -> Result<String> {
    let mut doc = parse(text)?;
    let mut cur = parse(current).context("in the current config")?;
    let mut changed = false;
    for (name, key) in SECRETS {
        let Some(value) = table(&mut cur, name).and_then(|t| t.get(key)).and_then(Item::as_value).cloned() else { continue };
        let Some(t) = table(&mut doc, name) else { continue };
        if t.contains_key(key) {
            continue;
        }
        t.insert(key, Item::Value(value));
        changed = true;
        if let Some(t) = doc.get_mut(name).and_then(Item::as_table_mut)
            && let Some(prefix) = t.decor().prefix().and_then(|p| p.as_str())
        {
            let prefix = prefix.replace(&note(key), "");
            t.decor_mut().set_prefix(prefix);
        }
    }
    Ok(if changed { doc.to_string() } else { text.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "# my setup\nbacklight = 50\n\n[obs]\nurl = \"ws://pc:4455\"\npassword = \"pw\"\n\n# HA\n[homeassistant]\ntoken = \"abc\" # long-lived\n";

    #[test]
    fn redacts_and_fills_back() {
        let r = redact(CONFIG).unwrap();
        assert!(!r.contains("pw") && !r.contains("abc"), "{r}");
        assert!(r.contains("# my setup") && r.contains("# HA\n") && r.contains("url = \"ws://pc:4455\""), "{r}");
        assert!(r.contains("[homeassistant]") && r.contains("token was left out"), "{r}");
        crate::config::Config::parse_unchecked(&r, std::path::Path::new(".")).unwrap();
        assert_eq!(fill(&r, CONFIG).unwrap(), CONFIG);
    }

    #[test]
    fn fill_keeps_what_the_text_says() {
        // A secret the text sets wins; a table it lacks stays absent.
        let text = "[obs]\npassword = \"new\"\n";
        assert_eq!(fill(text, CONFIG).unwrap(), text);
        // Nothing to fill from.
        let r = redact(CONFIG).unwrap();
        assert_eq!(fill(&r, "backlight = 1\n").unwrap(), r);
    }

    #[test]
    fn no_secrets_no_change() {
        let text = "# c\n[obs]\nurl = \"ws://x\"\n";
        assert_eq!(redact(text).unwrap(), text);
        // A dotted key becomes a table header, so the table is still there to fill.
        let r = redact("obs.password = \"pw\"\n").unwrap();
        assert!(r.contains("[obs]") && !r.contains("pw"), "{r}");
        assert!(fill(&r, CONFIG).unwrap().contains("password = \"pw\""));
    }
}
