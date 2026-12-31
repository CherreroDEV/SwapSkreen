use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Tecla con modificadores opcionales, p. ej. `Esc`, `F9` o `Ctrl+Shift+P`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyCombo {
    pub modifiers: Vec<u16>,
    pub key: u16,
}

impl KeyCombo {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop().filter(|k| !k.is_empty()).ok_or("falta la tecla")?;
        let modifiers = parts
            .iter()
            .map(|m| match m.to_ascii_lowercase().as_str() {
                "ctrl" => Ok(VK_CONTROL.0),
                "alt" => Ok(VK_MENU.0),
                "shift" => Ok(VK_SHIFT.0),
                other => Err(format!("modificador desconocido: {other:?}")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(KeyCombo { modifiers, key: parse_key(key)? })
    }
}

fn parse_key(name: &str) -> Result<u16, String> {
    let lower = name.to_ascii_lowercase();
    if let [c] = lower.as_bytes()
        && c.is_ascii_alphanumeric()
    {
        return Ok(c.to_ascii_uppercase() as u16);
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u16>().ok())
        && (1..=24).contains(&n)
    {
        return Ok(VK_F1.0 + n - 1);
    }
    Ok(match lower.as_str() {
        "esc" | "escape" => VK_ESCAPE.0,
        "space" | "espacio" => VK_SPACE.0,
        "enter" => VK_RETURN.0,
        "tab" => VK_TAB.0,
        "pause" | "pausa" => VK_PAUSE.0,
        _ => return Err(format!("tecla desconocida: {name:?}")),
    })
}

fn key_event(vk: u16, up: bool) -> INPUT {
    // Con scan code: muchos juegos ignoran las pulsaciones que solo llevan código virtual.
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX) };
    let mut flags = KEYEVENTF_SCANCODE;
    if scan & 0xff00 != 0 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: (scan & 0xff) as u16, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn send(events: &[INPUT]) -> bool {
    unsafe { SendInput(events, size_of::<INPUT>() as i32) as usize == events.len() }
}

/// Escribe en la ventana activa, sea cual sea: quien llama debe comprobar antes el foco.
/// `true` no garantiza la entrega; Windows no informa si la bloquea por elevación.
pub fn send_combo(combo: &KeyCombo, hold: Duration) -> bool {
    let keys = || combo.modifiers.iter().copied().chain([combo.key]);
    let down: Vec<INPUT> = keys().map(|k| key_event(k, false)).collect();
    let up: Vec<INPUT> = keys().rev().map(|k| key_event(k, true)).collect();
    let pressed = send(&down);
    std::thread::sleep(hold);
    // Soltar siempre, aunque la pulsación haya fallado a medias.
    send(&up) && pressed
}

/// Movimiento de ratón nulo: convierte a este proceso en el último en generar entrada.
pub(crate) fn send_neutral() {
    send(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }]);
}

fn is_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

/// Cualquier tecla o botón del ratón pulsado.
pub fn any_key_down() -> bool {
    (1..=254).any(is_down)
}

pub fn modifiers_down() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|k| is_down(k.0))
}

pub(crate) fn wait_while(max: Duration, busy: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while busy() {
        if start.elapsed() >= max {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(modifiers: &[VIRTUAL_KEY], key: VIRTUAL_KEY) -> Result<KeyCombo, String> {
        Ok(KeyCombo { modifiers: modifiers.iter().map(|m| m.0).collect(), key: key.0 })
    }

    #[test]
    fn parses_spec_keys() {
        assert_eq!(KeyCombo::parse("Esc"), combo(&[], VK_ESCAPE));
        assert_eq!(KeyCombo::parse("P"), combo(&[], VK_P));
        assert_eq!(KeyCombo::parse("Space"), combo(&[], VK_SPACE));
        assert_eq!(KeyCombo::parse("F9"), combo(&[], VK_F9));
        assert_eq!(KeyCombo::parse("ctrl + shift + p"), combo(&[VK_CONTROL, VK_SHIFT], VK_P));
    }

    #[test]
    fn rejects_invalid_keys() {
        for bad in ["", "+", "Ctrl+", "Foo", "Hyper+P", "F0", "F25", "ñ"] {
            assert!(KeyCombo::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn wait_while_times_out() {
        assert!(wait_while(Duration::from_millis(1), || false));
        assert!(!wait_while(Duration::from_millis(1), || true));
    }
}
