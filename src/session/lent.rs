//! "Keep my clipboard": what was on the clipboard while a take's words are on
//! it to be pasted, and putting it back. What you copy meanwhile stays.

use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The clipboard, or a stand-in under test.
#[derive(Clone, Copy)]
pub struct Board {
    pub read: fn() -> Option<String>,
    pub copy: fn(&str) -> Result<(), String>,
    /// A number that changes with every copy, by any app. None where there is
    /// no such thing: then the text itself is compared.
    pub count: fn() -> Option<i64>,
}

/// What was there, and what tells whether ours is still in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Lent {
    before: String,
    ours: String,
    count: Option<i64>,
}

impl Lent {
    /// `ours` was just put on the clipboard, in place of `before`.
    pub fn new(board: &Board, before: String, ours: &str) -> Lent {
        Lent {
            before,
            ours: ours.to_string(),
            count: (board.count)(),
        }
    }

    /// What was there, unless something else was copied since.
    pub fn before(self, board: &Board) -> Option<String> {
        let untouched = match (self.count, (board.count)()) {
            (Some(then), Some(now)) => then == now,
            _ => (board.read)().as_deref() == Some(self.ours.as_str()),
        };
        untouched.then_some(self.before)
    }

    /// Put it back now.
    pub fn give_back(self, board: &Board) {
        if let Some(text) = self.before(board) {
            let _ = (board.copy)(&text);
        }
    }
}

/// The one that is given back in a moment, with its turn: another paste before
/// that takes it over.
#[derive(Clone, Default)]
pub struct Pending(Arc<Mutex<(u64, Option<Lent>)>>);

impl Pending {
    /// Give it back after `wait`, once the paste has landed.
    pub fn give_back(&self, lent: Lent, board: Board, wait: Duration) {
        let Ok(mut held) = self.0.lock() else { return };
        held.0 += 1;
        held.1 = Some(lent);
        let (turn, all) = (held.0, self.0.clone());
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            // Held until it is copied, so a paste cannot come in between.
            if let Ok(mut held) = all.lock()
                && held.0 == turn
                && let Some(lent) = held.1.take()
            {
                lent.give_back(&board);
            }
        });
    }

    /// What was on the clipboard before the paste that is still waiting to be
    /// undone. It is the caller's to give back from here on.
    pub fn recall(&self, board: &Board) -> Option<String> {
        self.0.lock().ok()?.1.take()?.before(board)
    }
}

/// How many times anything was copied on this Mac.
pub fn count() -> Option<i64> {
    #[cfg(target_os = "macos")]
    {
        // A scripted run's clipboard is a file.
        if std::env::var_os("WRAT_CLIPBOARD_FILE").is_some() {
            return None;
        }
        mac::change_count()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, c_char, c_void};

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    /// `NSPasteboard.general.changeCount`.
    pub fn change_count() -> Option<i64> {
        type Object = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
        type Number = unsafe extern "C" fn(*mut c_void, *mut c_void) -> isize;
        let name = |s: &CStr| s.as_ptr();
        // SAFETY: two messages without arguments, called with the types their
        // methods have. Neither result is kept past the pool.
        unsafe {
            let class = objc_getClass(name(c"NSPasteboard"));
            if class.is_null() {
                return None;
            }
            let pool = objc_autoreleasePoolPush();
            let object: Object = std::mem::transmute(objc_msgSend as *const c_void);
            let number: Number = std::mem::transmute(objc_msgSend as *const c_void);
            let board = object(class, sel_registerName(name(c"generalPasteboard")));
            let count =
                (!board.is_null()).then(|| number(board, sel_registerName(name(c"changeCount"))));
            objc_autoreleasePoolPop(pool);
            count.map(|n| n as i64)
        }
    }
}

#[cfg(test)]
mod tests {
    /// It is only read here: the clipboard is the owner's.
    #[test]
    #[cfg(target_os = "macos")]
    fn the_clipboard_says_how_often_it_changed() {
        let first = super::mac::change_count().expect("a pasteboard");
        assert!(first >= 0 && super::mac::change_count().unwrap() >= first);
    }
}
