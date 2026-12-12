//! The global "show Mamuk" shortcut: checking what the user typed in Settings and writing it in
//! one canonical form, for example `Alt+Shift+M`.
//!
//! The settings page sends modifiers plus the key's `KeyboardEvent.code` (`KeyM`, `Digit1`, `F5`,
//! `Space`, ...). The Tauri global-shortcut plugin parses the same code names, so the canonical
//! form needs only one change before registering: `Win` becomes `Super` (see `to_plugin`).

/// Default: Alt+Shift+M. Ctrl+Alt combinations are avoided on purpose: on German, Polish and
/// many other layouts Ctrl+Alt is AltGr, so Ctrl+Alt+M would stop the user typing "µ".
pub const DEFAULT_SHORTCUT: &str = "Alt+Shift+M";

const MODIFIERS: [&str; 4] = ["Ctrl", "Alt", "Shift", "Win"];

/// Check a shortcut and return it in canonical form (`Ctrl+Alt+Shift+Win+Key`). An empty string
/// means "no shortcut" and is returned as `None`.
pub fn normalize(input: &str) -> Result<Option<String>, String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    let mut mods = [false; 4];
    let mut key: Option<String> = None;
    for token in input.split('+').map(str::trim) {
        if token.is_empty() {
            return Err(format!("“{input}” is not a valid shortcut."));
        }
        let modifier = match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Some(0),
            "alt" | "option" => Some(1),
            "shift" => Some(2),
            "win" | "super" | "meta" | "cmd" | "command" => Some(3),
            _ => None,
        };
        match (modifier, &key) {
            (Some(i), None) => mods[i] = true,
            (None, None) => {
                key = Some(
                    canonical_key(token).ok_or_else(|| format!("{token} cannot be used in a shortcut."))?,
                )
            }
            // A modifier or a second key after the main key.
            (_, Some(_)) => {
                return Err(format!("“{input}” has more than one key; use modifiers plus one key."));
            }
        }
    }
    let key = key.ok_or_else(|| "Add a key after the modifiers, for example Alt+Shift+M.".to_string())?;
    if !(mods[0] || mods[1] || mods[3]) {
        return Err("Use Ctrl, Alt or Win in the shortcut, so it does not block normal typing.".into());
    }
    let mut parts: Vec<&str> = MODIFIERS.iter().zip(mods).filter(|(_, on)| *on).map(|(m, _)| *m).collect();
    parts.push(&key);
    Ok(Some(parts.join("+")))
}

/// The canonical shortcut in the plugin's syntax.
pub fn to_plugin(canonical: &str) -> String {
    canonical.split('+').map(|t| if t == "Win" { "Super" } else { t }).collect::<Vec<_>>().join("+")
}

/// `KeyM`/`m` → `M`, `Digit1` → `1`, and named keys in their `KeyboardEvent.code` spelling.
fn canonical_key(token: &str) -> Option<String> {
    let upper = token.to_ascii_uppercase();
    let bare = upper.strip_prefix("KEY").filter(|r| r.len() == 1).or_else(|| upper.strip_prefix("DIGIT"));
    let single = bare.unwrap_or(&upper);
    if single.len() == 1 && single.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(single.to_string());
    }
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u8>().ok())
        && (1..=24).contains(&n)
    {
        return Some(format!("F{n}"));
    }
    const NAMED: [&str; 27] = [
        "Space",
        "Enter",
        "Tab",
        "Backquote",
        "Minus",
        "Equal",
        "BracketLeft",
        "BracketRight",
        "Backslash",
        "Semicolon",
        "Quote",
        "Comma",
        "Period",
        "Slash",
        "Insert",
        "Delete",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "Pause",
        "PrintScreen",
        "Backspace",
    ];
    if let Some(name) = NAMED.iter().find(|n| n.eq_ignore_ascii_case(token)) {
        return Some((*name).to_string());
    }
    let digit = upper.strip_prefix("NUMPAD").filter(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit())?;
    Some(format!("Numpad{digit}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_order_and_key_names() {
        assert_eq!(normalize("shift+alt+KeyM"), Ok(Some("Alt+Shift+M".into())));
        assert_eq!(normalize(" Win + Digit1 "), Ok(Some("Win+1".into())));
        assert_eq!(normalize("ctrl+shift+space"), Ok(Some("Ctrl+Shift+Space".into())));
        assert_eq!(normalize("Alt+f12"), Ok(Some("Alt+F12".into())));
        assert_eq!(normalize("Ctrl+Alt+Numpad5"), Ok(Some("Ctrl+Alt+Numpad5".into())));
        assert_eq!(normalize(DEFAULT_SHORTCUT), Ok(Some(DEFAULT_SHORTCUT.into())));
    }

    #[test]
    fn empty_means_off() {
        assert_eq!(normalize("  "), Ok(None));
    }

    #[test]
    fn rejects_shortcuts_that_would_block_typing_or_are_malformed() {
        assert!(normalize("M").is_err());
        assert!(normalize("Shift+M").is_err());
        assert!(normalize("Ctrl+Alt").is_err());
        assert!(normalize("Ctrl+M+K").is_err());
        assert!(normalize("Ctrl+M+Shift").is_err());
        assert!(normalize("Ctrl++M").is_err());
        assert!(normalize("Ctrl+F25").is_err());
        assert!(normalize("Ctrl+Hyper").is_err());
    }

    #[test]
    fn plugin_syntax() {
        assert_eq!(to_plugin("Ctrl+Win+M"), "Ctrl+Super+M");
        assert_eq!(to_plugin("Alt+Shift+M"), "Alt+Shift+M");
    }
}
