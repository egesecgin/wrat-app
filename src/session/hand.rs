//! The keys wrat presses for you, and the check before each that they land in
//! the app the take came from.

use std::time::Duration;

/// How long the app gets to come back to the front, how often it is looked
/// for, and how long its window gets to take the keys once it is there.
const COMES: Duration = Duration::from_millis(1500);
const LOOK: Duration = Duration::from_millis(40);
const SETTLES: Duration = Duration::from_millis(120);

/// Why a take was not pasted: another app would have had it.
pub const AWAY: &str = "Another app in front. The text is on the clipboard";
/// Why Return was not pressed after a paste.
pub const LEFT: &str = "Return not pressed. Another app came to the front";

/// See to it that `app` is in front. One look when it is there already, as it
/// nearly always is; otherwise it is asked to come and waited for.
pub fn aim(
    app: &str,
    mut front: impl FnMut() -> Option<String>,
    bring: impl FnOnce(),
    nap: impl Fn(Duration),
) -> Result<(), String> {
    let mut there = || front().as_deref() == Some(app);
    if there() {
        return Ok(());
    }
    bring();
    let mut waited = Duration::ZERO;
    while waited < COMES {
        nap(LOOK);
        waited += LOOK;
        if there() {
            nap(SETTLES);
            if there() {
                return Ok(());
            }
        }
    }
    Err(AWAY.into())
}

/// Put the clipboard into the app the take came from.
pub fn paste(app: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use wrat_core::paste;
        // Not allowed to press keys: that is said, and no app is moved.
        if paste::can_post_keys() {
            // The capsule never took focus, so the app is normally still in
            // front. If you clicked away meanwhile, switch back first.
            let bring = || {
                let _ = std::process::Command::new("open")
                    .args(["-b", app])
                    .status();
            };
            aim(app, paste::frontmost, bring, std::thread::sleep)?;
        }
        paste::paste_here()
    }
    #[cfg(not(target_os = "macos"))]
    {
        wrat_core::paste::paste_into(app)
    }
}

/// Press Return in the app the text was just pasted into, if it is still the
/// one in front.
pub fn press_return(app: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if !wrat_core::paste::can_post_keys() {
            return Err("pasted, but could not press Return".into());
        }
        // The app is still taking in what was pasted.
        std::thread::sleep(Duration::from_millis(150));
        if wrat_core::paste::frontmost().as_deref() != Some(app) {
            return Err(LEFT.into());
        }
        mac::press_return()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        wrat_core::paste::press_return()
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceCreate(state: i32) -> *mut c_void;
        fn CGEventCreateKeyboardEvent(source: *mut c_void, key: u16, down: bool) -> *mut c_void;
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut c_void);
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    /// Core's own waits first and presses after, with no look in between.
    pub fn press_return() -> Result<(), String> {
        const RETURN: u16 = 36;
        const HID_STATE: i32 = 1;
        const SESSION_TAP: u32 = 1;
        // SAFETY: every object made here is released here, once.
        unsafe {
            let source = CGEventSourceCreate(HID_STATE);
            let mut made = true;
            for down in [true, false] {
                let event = CGEventCreateKeyboardEvent(source, RETURN, down);
                if event.is_null() {
                    made = false;
                    break;
                }
                CGEventSetFlags(event, 0);
                CGEventPost(SESSION_TAP, event);
                CFRelease(event);
                // Some apps drop a press and release in the same moment.
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
            if !source.is_null() {
                CFRelease(source);
            }
            if made {
                Ok(())
            } else {
                Err("pasted, but could not press Return".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const MAIL: &str = "com.apple.mail";
    const NOTES: &str = "com.apple.Notes";

    /// Aim at Mail while `at(n)` is in front at the nth look. The result, how
    /// many looks it took, whether Mail was asked to come, and the wait.
    fn aimed(at: impl Fn(u32) -> &'static str) -> (Result<(), String>, u32, bool, Duration) {
        let (looks, asked, slept) = (Cell::new(0), Cell::new(false), Cell::new(Duration::ZERO));
        let front = || {
            looks.set(looks.get() + 1);
            Some(at(looks.get()).to_string())
        };
        let how = aim(
            MAIL,
            front,
            || asked.set(true),
            |d| slept.set(slept.get() + d),
        );
        (how, looks.get(), asked.get(), slept.get())
    }

    #[test]
    fn the_app_in_front_costs_one_look_and_no_wait() {
        assert_eq!(aimed(|_| MAIL), (Ok(()), 1, false, Duration::ZERO));
    }

    #[test]
    fn an_app_that_comes_late_is_waited_for() {
        let (how, looks, asked, slept) = aimed(|n| if n < 10 { NOTES } else { MAIL });
        assert_eq!((how, looks, asked), (Ok(()), 11, true));
        assert!(slept < COMES);
    }

    /// Nothing is pressed when another app keeps the front, or takes it back.
    #[test]
    fn another_app_in_front_gets_no_keys() {
        let (how, _, asked, slept) = aimed(|_| NOTES);
        assert_eq!((how, asked), (Err(AWAY.into()), true));
        assert!(slept < COMES * 2);
        let back_and_forth = |n| if n % 2 == 0 { MAIL } else { NOTES };
        assert_eq!(aimed(back_and_forth).0, Err(AWAY.into()));
    }
}
