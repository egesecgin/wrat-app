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
        // ⌘1..⌘8: switch sidebar tabs when not in first-run setup.
        if s.setup.is_none()
            && let Key::Command(c @ '1'..='8') = ev.key
        {
            let tab = match c {
                '1' => Tab::Home,
                '2' => Tab::History,
                '3' => Tab::Look,
                '4' => Tab::Engine,
                '5' => Tab::Shortcuts,
                '6' => Tab::Cleanup,
                '7' => Tab::Access,
                _ => Tab::About,
            };
            s.go(tab);
            return true;
        }
        // Single-key shortcuts: only when no text input is focused and no
        // command/control/alt modifier is held.
        if s.typing() || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
            return false;
        }
        // ? anywhere no text is being typed: every shortcut.
        if matches!(&ev.key, Key::Text(t) if t == "?") {
            s.toggle_sheet();
            return true;
        }
        if s.setup.is_some() {
            return false;
        }
        if s.tab == Tab::History {
            let shown = s.hits.ids.len().min(s.show);
            match &ev.key {
                Key::Text(t) if t == "j" && shown > 0 => {
                    s.selected = (s.selected + 1).min(shown - 1);
                    s.picking = true;
                    tx.scroll_into_view(format!("entry{}", s.selected));
                    return true;
                }
                Key::Text(t) if t == "k" && shown > 0 => {
                    s.selected = s.selected.saturating_sub(1);
                    s.picking = true;
                    tx.scroll_into_view(format!("entry{}", s.selected));
                    return true;
                }
                Key::Enter if shown > 0 => {
                    s.copy_selected();
                    return true;
                }
                _ => {}
            }
        }
        if let Key::Text(t) = &ev.key {
            match t.as_str() {
                "v" => {
                    s.cycle_view();
                    return true;
                }
                "t" => {
                    s.cycle_palette();
                    return true;
                }
                "c" => {
                    s.copy_latest();
                    return true;
                }
                "u" => {
                    s.toggle_raw();
                    return true;
                }
                "d" => {
                    s.toggle_overlay_mode();
                    return true;
                }
                _ => {}
            }
        }
        return false;
    };
    if ev.key == Key::Escape {
        s.capturing = None;
        s.listen();
        return true;
    }
    let Some(name) = key_name(ev, tx) else {
        return true;
    };
    let m = ev.mods;
    let combo = Combo {
        cmd: if cfg!(target_os = "macos") {
            m.cmd
        } else {
            m.logo
        },
        ctrl: m.ctrl,
        alt: m.alt,
        shift: m.shift,
        key: name,
    };
    s.set_slot(slot, Some(combo));
    true
}

/// How long the keys stay lit after a press on the setup's shortcut step.
const LIT: Duration = Duration::from_millis(450);

/// Runs between frames: follows a download, and while a shortcut is being
/// recorded watches the modifier keys directly, which is how a bare ⌃⇧ or a
/// single right ⌥ can be a shortcut.
pub fn poll(s: &mut Studio, _now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    // An answer given in System Settings shows here by itself.
    if (s.open || s.setup == Some(0))
        && (s.setup == Some(0) || matches!(s.tab, Tab::Access | Tab::Home))
        && cfg!(target_os = "macos")
    {
        tx.wake_after(Duration::from_millis(500));
        if s.refresh_access() {
            changed = true;
            s.sync_meter();
        }
    }
    // The setup's microphone check: a voice came through.
    if let Some(meter) = &s.meter {
        tx.wake_after(Duration::from_millis(150));
        let heard = meter.heard();
        changed |= heard != s.heard || meter.trouble().is_some();
        s.heard = heard;
    }
    // A press on the setup's shortcut step stays lit for a moment.
    if let Some(at) = s.pressed {
        if at.elapsed() > LIT {
            s.pressed = None;
            changed = true;
        } else {
            tx.wake_after(Duration::from_millis(60));
        }
    }
    changed |= s.follow_library(tx);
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
    let Some(slot) = s.capturing else {
        return changed;
    };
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
        Combo {
            key: keys[0].to_string(),
            ..Combo::default()
        }
    } else {
        hotkeys::combo_from_mask(seen)
    };
    s.set_slot(slot, Some(combo));
    true
}
