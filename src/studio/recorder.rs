//! Key handling: the shortcut recorder, and what runs between frames.

use super::*;

/// The name a key goes by in a shortcut.
pub(super) fn key_name(ev: &KeyEvent, tx: &Tx) -> Option<String> {
    Some(match &ev.key {
        Key::Function(n) => format!("f{n}"),
        Key::Enter => "enter".into(),
        Key::Tab => "tab".into(),
        Key::Backspace => "backspace".into(),
        Key::Delete => "delete".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Home => "home".into(),
        Key::End => "end".into(),
        Key::PageUp => "pageup".into(),
        Key::PageDown => "pagedown".into(),
        Key::Insert => "insert".into(),
        Key::Text(_) | Key::Command(_) => {
            // The key itself, not what it types with modifiers held.
            let base = tx.key_base().or(match &ev.key {
                Key::Command(c) => Some(*c),
                Key::Text(t) => t.chars().next(),
                _ => None,
            })?;
            match base {
                ' ' => "space".into(),
                '-' => "minus".into(),
                '=' => "equal".into(),
                ',' => "comma".into(),
                '.' => "period".into(),
                '/' => "slash".into(),
                '`' => "backquote".into(),
                ';' => "semicolon".into(),
                '\'' => "quote".into(),
                '\\' => "backslash".into(),
                '[' => "bracketleft".into(),
                ']' => "bracketright".into(),
                c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase().to_string(),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// A key reached the window. While a shortcut is being recorded, it is the
/// shortcut.
pub fn on_key(s: &mut Studio, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(slot) = s.capturing else {
        if matches!(ev.key, Key::Command('w')) {
            tx.close_window();
            return true;
        }
        // ⌘F on any page: search the history.
        if matches!(ev.key, Key::Command('f')) {
            s.open_search(tx);
            return true;
        }
        return false;
    };
    if ev.key == Key::Escape {
        s.capturing = None;
        s.listen();
        return true;
    }
    let Some(name) = key_name(ev, tx) else { return true };
    let m = ev.mods;
    let combo = Combo {
        cmd: if cfg!(target_os = "macos") { m.cmd } else { m.logo },
        ctrl: m.ctrl,
        alt: m.alt,
        shift: m.shift,
        key: name,
    };
    s.set_slot(slot, Some(combo));
    true
}

/// Runs between frames: follows a download, and while a shortcut is being
/// recorded watches the modifier keys directly, which is how a bare ⌃⇧ or a
/// single right ⌥ can be a shortcut.
pub fn poll(s: &mut Studio, _now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    // An answer given in System Settings shows here by itself.
    if s.open && matches!(s.tab, Tab::Access | Tab::Home) && cfg!(target_os = "macos") {
        tx.wake_after(Duration::from_millis(900));
        changed |= s.refresh_access();
    }
    if let Some(dl) = s.download.clone() {
        tx.wake_after(Duration::from_millis(120));
        changed = true;
        if let Some(result) = dl.finished() {
            s.download = None;
            match result {
                Ok(()) => {
                    s.cfg.models.insert(dl.engine.clone(), dl.model_id.clone());
                    s.note = format!("{} is ready", dl.model_id);
                    s.changed();
                }
                Err(e) => s.note = e,
            }
            s.models = engine::models(&s.engine_id());
        }
    }
    if let Some(done) = s.warm.as_ref().map(|job| job.finished()) {
        tx.wake_after(Duration::from_millis(300));
        if let Some(result) = done {
            s.warm = None;
            s.models = engine::models(&s.engine_id());
            s.note = match result {
                Ok(()) => "The model is ready".into(),
                Err(e) => e,
            };
            changed = true;
        }
    }

    const DIRTY: u64 = 1 << 63;
    let Some(slot) = s.capturing else { return changed };
    tx.wake_after(Duration::from_millis(30));
    let held = hotkeys::held_modifiers().unwrap_or(0);
    let keys = hotkeys::sided_keys_held();
    if held != 0 || !keys.is_empty() {
        s.capture_mods |= held;
        for k in keys {
            if !s.capture_keys.contains(&k) {
                s.capture_keys.push(k);
            }
        }
        if hotkeys::other_key_held() {
            s.capture_mods |= DIRTY;
        }
        return changed;
    }
    let seen = std::mem::take(&mut s.capture_mods);
    let keys = std::mem::take(&mut s.capture_keys);
    if seen & DIRTY != 0 || (seen == 0 && keys.is_empty()) {
        return changed;
    }
    // One modifier key held and let go is that key; several are a chord.
    let combo = if keys.len() == 1 && seen.count_ones() <= 1 {
        Combo { key: keys[0].to_string(), ..Combo::default() }
    } else {
        hotkeys::combo_from_mask(seen)
    };
    s.set_slot(slot, Some(combo));
    true
}
