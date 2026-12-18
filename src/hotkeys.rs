use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1,
    VK_F12, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_NEXT, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    VK_SPACE, VK_TAB, VK_UP,
};

pub const HOTKEY_TOGGLE_ID: i32 = 1;

pub fn parse_hotkey(combo: &str) -> Result<(HOT_KEY_MODIFIERS, u32, String), String> {
    let trimmed = combo.trim();
    if trimmed.is_empty() {
        return Err("El atajo no puede estar vacío".into());
    }

    let mut mods = HOT_KEY_MODIFIERS(0);
    let mut mod_labels: Vec<&'static str> = Vec::new();
    let mut key_token: Option<&str> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => {
                if (mods & MOD_CONTROL).0 == 0 {
                    mods |= MOD_CONTROL;
                    mod_labels.push("Ctrl");
                }
            }
            "alt" => {
                if (mods & MOD_ALT).0 == 0 {
                    mods |= MOD_ALT;
                    mod_labels.push("Alt");
                }
            }
            "shift" => {
                if (mods & MOD_SHIFT).0 == 0 {
                    mods |= MOD_SHIFT;
                    mod_labels.push("Shift");
                }
            }
            "super" | "win" | "meta" | "cmd" => {
                if (mods & MOD_WIN).0 == 0 {
                    mods |= MOD_WIN;
                    mod_labels.push("Super");
                }
            }
            _ => {
                if key_token.is_some() {
                    return Err(format!("Atajo inválido '{trimmed}': demasiadas teclas principales"));
                }
                key_token = Some(part);
            }
        }
    }

    let key_str = key_token.ok_or_else(|| format!("Atajo incompleto '{trimmed}'"))?;
    let (vk, canonical_key, is_fn_key) = parse_key_name(key_str)
        .ok_or_else(|| format!("Tecla no soportada en atajo: '{key_str}'"))?;

    if mods.0 == 0 && !is_fn_key {
        return Err("Usa un modificador (Alt, Ctrl, Shift) + tecla, o una tecla F1–F12.".into());
    }

    let mut canonical_parts: Vec<String> = mod_labels.into_iter().map(String::from).collect();
    canonical_parts.push(canonical_key);

    Ok((mods | MOD_NOREPEAT, vk, canonical_parts.join("+")))
}

fn parse_key_name(token: &str) -> Option<(u32, String, bool)> {
    let upper = token.trim().to_ascii_uppercase();
    if upper.len() == 1 {
        let ch = upper.as_bytes()[0];
        if ch.is_ascii_alphabetic() || ch.is_ascii_digit() {
            return Some((ch as u32, upper, false));
        }
    }

    if let Some(num_str) = upper.strip_prefix('F') {
        if let Ok(num) = num_str.parse::<u32>() {
            if (1..=12).contains(&num) {
                return Some((VK_F1.0 as u32 + (num - 1), format!("F{num}"), true));
            }
        }
    }

    match upper.as_str() {
        "SPACE" | "SPACEBAR" => Some((VK_SPACE.0 as u32, "Space".into(), false)),
        "TAB" => Some((VK_TAB.0 as u32, "Tab".into(), false)),
        "ENTER" | "RETURN" => Some((VK_RETURN.0 as u32, "Enter".into(), false)),
        "BACKSPACE" => Some((VK_BACK.0 as u32, "Backspace".into(), false)),
        "INSERT" => Some((VK_INSERT.0 as u32, "Insert".into(), false)),
        "DELETE" | "DEL" => Some((VK_DELETE.0 as u32, "Delete".into(), false)),
        "HOME" => Some((VK_HOME.0 as u32, "Home".into(), false)),
        "END" => Some((VK_END.0 as u32, "End".into(), false)),
        "PAGEUP" | "PGUP" => Some((VK_PRIOR.0 as u32, "PageUp".into(), false)),
        "PAGEDOWN" | "PGDN" => Some((VK_NEXT.0 as u32, "PageDown".into(), false)),
        "UP" | "ARROWUP" => Some((VK_UP.0 as u32, "Up".into(), false)),
        "DOWN" | "ARROWDOWN" => Some((VK_DOWN.0 as u32, "Down".into(), false)),
        "LEFT" | "ARROWLEFT" => Some((VK_LEFT.0 as u32, "Left".into(), false)),
        "RIGHT" | "ARROWRIGHT" => Some((VK_RIGHT.0 as u32, "Right".into(), false)),
        _ => None,
    }
}

pub fn format_vk_hotkey(ctrl: bool, alt: bool, shift: bool, win: bool, vk: u32) -> Option<String> {
    let modifier_vks = [
        VK_CONTROL.0 as u32,
        VK_LCONTROL.0 as u32,
        VK_RCONTROL.0 as u32,
        VK_SHIFT.0 as u32,
        VK_LSHIFT.0 as u32,
        VK_RSHIFT.0 as u32,
        VK_MENU.0 as u32,
        VK_LMENU.0 as u32,
        VK_RMENU.0 as u32,
        VK_LWIN.0 as u32,
        VK_RWIN.0 as u32,
        VK_ESCAPE.0 as u32,
    ];
    if modifier_vks.contains(&vk) {
        return None;
    }

    let (key_name, is_fn_key) = if (VK_F1.0 as u32..=VK_F12.0 as u32).contains(&vk) {
        (format!("F{}", vk - VK_F1.0 as u32 + 1), true)
    } else if (b'A' as u32..=b'Z' as u32).contains(&vk) || (b'0' as u32..=b'9' as u32).contains(&vk) {
        ((vk as u8 as char).to_string(), false)
    } else if vk == VK_SPACE.0 as u32 {
        ("Space".to_string(), false)
    } else if vk == VK_TAB.0 as u32 {
        ("Tab".to_string(), false)
    } else if vk == VK_RETURN.0 as u32 {
        ("Enter".to_string(), false)
    } else if vk == VK_INSERT.0 as u32 {
        ("Insert".to_string(), false)
    } else if vk == VK_DELETE.0 as u32 {
        ("Delete".to_string(), false)
    } else if vk == VK_HOME.0 as u32 {
        ("Home".to_string(), false)
    } else if vk == VK_END.0 as u32 {
        ("End".to_string(), false)
    } else if vk == VK_PRIOR.0 as u32 {
        ("PageUp".to_string(), false)
    } else if vk == VK_NEXT.0 as u32 {
        ("PageDown".to_string(), false)
    } else if vk == VK_UP.0 as u32 {
        ("Up".to_string(), false)
    } else if vk == VK_DOWN.0 as u32 {
        ("Down".to_string(), false)
    } else if vk == VK_LEFT.0 as u32 {
        ("Left".to_string(), false)
    } else if vk == VK_RIGHT.0 as u32 {
        ("Right".to_string(), false)
    } else {
        return None;
    };

    let mut parts: Vec<String> = Vec::new();
    if ctrl {
        parts.push("Ctrl".into());
    }
    if alt {
        parts.push("Alt".into());
    }
    if shift {
        parts.push("Shift".into());
    }
    if win {
        parts.push("Super".into());
    }
    if parts.is_empty() && !is_fn_key {
        return None;
    }
    parts.push(key_name);
    Some(parts.join("+"))
}

pub fn register_toggle_shortcut(hwnd: HWND, combo: &str) -> Result<String, String> {
    let (mods, vk, canonical) = parse_hotkey(combo)?;
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_TOGGLE_ID);
        RegisterHotKey(Some(hwnd), HOTKEY_TOGGLE_ID, mods, vk)
            .map_err(|e| format!("No se pudo registrar el atajo '{canonical}': {e}"))?;
    }
    Ok(canonical)
}

pub fn unregister_toggle_shortcut(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_TOGGLE_ID);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hotkeys() {
        let (mods, vk, label) = parse_hotkey("Alt+Space").unwrap();
        assert_eq!(vk, VK_SPACE.0 as u32);
        assert_ne!((mods & MOD_ALT).0, 0);
        assert_eq!(label, "Alt+Space");

        let (mods, vk, label) = parse_hotkey("ctrl + shift + l").unwrap();
        assert_eq!(vk, b'L' as u32);
        assert_ne!((mods & MOD_CONTROL).0, 0);
        assert_ne!((mods & MOD_SHIFT).0, 0);
        assert_eq!(label, "Ctrl+Shift+L");

        let (mods, vk, label) = parse_hotkey("F8").unwrap();
        assert_eq!(vk, VK_F1.0 as u32 + 7);
        assert_eq!((mods & MOD_ALT).0, 0);
        assert_eq!(label, "F8");
    }

    #[test]
    fn rejects_unmodified_non_fn_key() {
        assert!(parse_hotkey("A").is_err());
        assert!(parse_hotkey("").is_err());
    }
}
