//! The words of a take on the display and the capsule: broken into lines
//! here, one element per word, so a word that was there stays where it was
//! while new ones arrive after it.

use rune::text::{advance, measure};
use rune::tok::TextStyle;
use rune::{Color, Direction, El, Spring, SpringPair, Transition, el, row, text};
use std::cell::Cell;
use wrat_core::live::LiveText as Heard;

/// One word, or one character of a script written without spaces.
#[derive(Clone, Debug)]
struct Word {
    text: String,
    settled: bool,
    /// A space comes before it.
    spaced: bool,
    /// Goes up when another word takes this one's place, so the new one
    /// fades in. "meet" growing into "meeting" is the same word.
    turn: u32,
    /// Its width, and the type size that was measured at.
    wide: Cell<(f32, f32)>,
}

impl Word {
    fn width(&self, style: TextStyle) -> f32 {
        let (size, wide) = self.wide.get();
        if size == style.size {
            return wide;
        }
        let wide = measure(&self.text, &[], style, None).0;
        self.wide.set((style.size, wide));
        wide
    }
}

/// The words of a take, in order.
#[derive(Clone, Debug, Default)]
pub struct Spoken {
    words: Vec<Word>,
    /// The most lines they have taken at a width, see `hear`.
    held: (f32, usize),
}

/// How a block of words is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    pub style: TextStyle,
    /// Points. The room for a line, and from one line to the next.
    pub width: f32,
    pub leading: f32,
    /// Lines shown at once.
    pub rows: usize,
}

/// How bright a line is, counted up from the newest.
const ROWS: [f32; 3] = [1.0, 0.9, 0.66];
/// The words that may still change.
pub const TENTATIVE: f32 = 0.66;
/// New words, and lines moving up.
const EASE: SpringPair = SpringPair::new(Spring::new(0.38, 0.0), Spring::new(0.22, 0.0));
const RISE: Spring = Spring::new(0.5, 0.0);

/// Scripts that put no spaces between words: a line may break anywhere.
fn unspaced(c: char) -> bool {
    matches!(c as u32, 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF
        | 0x3040..=0x30FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

/// Marks that stay with the character before them.
fn clings(c: char) -> bool {
    matches!(
        c,
        '、' | '。' | '，' | '．' | '！' | '？' | '」' | '』' | '）' | '：' | '；' | 'ー' | '々'
    ) || matches!(c as u32, 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x3099 | 0x309A)
        || (!c.is_alphanumeric() && !unspaced(c) && !c.is_whitespace())
}

fn right_to_left(text: &str) -> bool {
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF))
}

/// `text` as words, onto `out`.
fn split(text: &str, settled: bool, out: &mut Vec<(String, bool, bool)>) {
    for chunk in text.split_whitespace() {
        let mut fresh = true;
        let mut open = false;
        for c in chunk.chars() {
            let alone = unspaced(c) && !clings(c);
            match out.last_mut() {
                Some(last) if !fresh && !alone && (open || clings(c)) => last.0.push(c),
                _ => out.push((c.to_string(), settled, fresh)),
            }
            // After a character that stands alone, the next word starts anew.
            open = !alone && (open || !clings(c) || fresh);
            fresh = false;
        }
    }
}

/// The same word, further along: more of it was heard, or its capital or
/// its comma came later.
fn same_word(a: &str, b: &str) -> bool {
    let bare = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (a, b) = (bare(a), bare(b));
    a == b || (!a.is_empty() && b.starts_with(&a))
}

impl Spoken {
    /// The words of a finished text.
    pub fn of(text: &str) -> Spoken {
        let mut s = Spoken::default();
        s.take_in(&Heard {
            settled: text.to_string(),
            tentative: String::new(),
        });
        s
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// What was heard is now `heard`. `at` is how it is being shown: the
    /// lines never go down again while the last words are still changing,
    /// or every second guess would make the whole text hop.
    /// Says whether anything changed.
    pub fn hear(&mut self, heard: &Heard, at: Setting) -> bool {
        if !self.take_in(heard) {
            return false;
        }
        let rows = self.lines(at).len();
        let held = if self.held.0 == at.width && !heard.tentative.trim().is_empty() {
            self.held.1
        } else {
            0
        };
        self.held = (at.width, rows.max(held.min(rows + 1)));
        true
    }

    fn take_in(&mut self, heard: &Heard) -> bool {
        let mut parts = Vec::new();
        split(&heard.settled, true, &mut parts);
        split(&heard.tentative, false, &mut parts);
        let same = parts.len() == self.words.len()
            && parts
                .iter()
                .zip(&self.words)
                .all(|((text, settled, _), w)| *text == w.text && *settled == w.settled);
        if same {
            return false;
        }
        self.words.truncate(parts.len());
        for (i, (text, settled, spaced)) in parts.into_iter().enumerate() {
            match self.words.get_mut(i) {
                Some(w) => {
                    if w.text != text {
                        if !same_word(&w.text, &text) {
                            w.turn += 1;
                        }
                        w.text = text;
                        w.wide.set((0.0, 0.0));
                    }
                    (w.settled, w.spaced) = (settled, spaced);
                }
                None => self.words.push(Word {
                    text,
                    settled,
                    spaced,
                    turn: 0,
                    wide: Cell::new((0.0, 0.0)),
                }),
            }
        }
        true
    }

    /// Where each line ends, as an index past its last word. Filled in
    /// order, so more words never move the ones before them.
    fn lines(&self, at: Setting) -> Vec<usize> {
        let space = advance(" ", at.style);
        let (mut ends, mut used) = (Vec::new(), 0.0f32);
        for (i, w) in self.words.iter().enumerate() {
            let gap = if w.spaced && used > 0.0 { space } else { 0.0 };
            let wide = w.width(at.style);
            if used > 0.0 && used + gap + wide > at.width {
                ends.push(i);
                used = wide;
            } else {
                used += gap + wide;
            }
        }
        if !self.words.is_empty() {
            ends.push(self.words.len());
        }
        ends
    }

    /// Lines the words take, up to what is shown.
    pub fn rows(&self, at: Setting) -> usize {
        self.total(at).min(at.rows)
    }

    fn total(&self, at: Setting) -> usize {
        let rows = self.lines(at).len();
        if self.held.0 == at.width {
            rows.max(self.held.1)
        } else {
            rows
        }
    }

    fn word(&self, i: usize, first: bool, at: Setting, ink: Color, still: bool) -> El {
        let w = &self.words[i];
        let gap = if first || !w.spaced {
            0.0
        } else {
            advance(" ", at.style)
        };
        let enter = if still {
            Transition::none()
        } else {
            Transition::offset(0.0, at.leading * 0.14)
                .combined(Transition::opacity())
                .springs(EASE)
        };
        text(w.text.clone())
            .key(format!("w{i}.{}", w.turn))
            .font(at.style)
            .color(ink)
            .single_line()
            .max_w(at.width)
            .truncate()
            .ml(gap)
            .opacity(if w.settled { 1.0 } else { TENTATIVE })
            .opacity_motion(Spring::new(0.45, 0.0))
            .transition(enter)
    }

    /// The last lines of the words, the newest at the bottom, in a box
    /// `at.width` wide and as tall as the lines it shows.
    pub fn block(&self, key: &'static str, at: Setting, ink: Color, still: bool) -> El {
        let ends = self.lines(at);
        let total = self.total(at);
        let tall = at.rows as f32 * at.leading;
        // One more than shows, so the line that leaves can fade as it goes.
        let from = total.saturating_sub(at.rows + 1);
        let lines = (from..ends.len()).map(|n| {
            let start = if n == 0 { 0 } else { ends[n - 1] };
            let up = total - 1 - n;
            let mut line = row()
                .key(format!("l{n}"))
                .absolute(0.0, n as f32 * at.leading)
                .size(at.width, at.leading)
                .center_y()
                .opacity(
                    ROWS.get(up)
                        .copied()
                        .filter(|_| up < at.rows)
                        .unwrap_or(0.0),
                )
                .opacity_motion(RISE)
                .children((start..ends[n]).map(|i| self.word(i, i == start, at, ink, still)));
            if self
                .words
                .get(start)
                .is_some_and(|w| right_to_left(&w.text))
            {
                line = line.dir(Direction::Rtl);
            }
            line
        });
        let block = el().key(key).size(at.width, tall).a11y_hidden();
        swapped(block, still).child(
            el().key("stack")
                .absolute(0.0, 0.0)
                .size(at.width, tall)
                .offset(0.0, tall - total as f32 * at.leading)
                .offset_motion(RISE)
                .children(lines),
        )
    }

    /// The words on one line `width` wide: once they no longer fit it runs
    /// to the left, the newest always in sight, the oldest fading out.
    pub fn ticker(&self, key: &'static str, at: Setting, ink: Color, still: bool) -> El {
        let space = advance(" ", at.style);
        let mut x = 0.0;
        let mut placed = Vec::with_capacity(self.words.len());
        for w in &self.words {
            if w.spaced && x > 0.0 {
                x += space;
            }
            placed.push(x);
            x += w.width(at.style);
        }
        let back = (at.width - x).min(0.0);
        // Only what is near the window: a long take is thousands of words.
        let first = placed.partition_point(|p| p + back < -at.width);
        let words = (first..self.words.len()).map(|i| {
            row()
                .key(format!("at{i}"))
                .absolute(placed[i], 0.0)
                .size(self.words[i].width(at.style) + 1.0, at.leading)
                .center_y()
                .child(self.word(i, true, at, ink, still))
        });
        // The spring of the words in it: when the window grows to the left,
        // the two moves cancel out and the words stay where they are.
        let line = el()
            .key(key)
            .size(at.width, at.leading)
            .motion(RISE)
            .a11y_hidden();
        swapped(line, still)
            .clip_fade(
                if back < 0.0 {
                    (at.width * 0.22).min(28.0)
                } else {
                    0.0
                },
                0.0,
                0.0,
                0.0,
            )
            .child(
                el().key("stack")
                    .absolute(0.0, 0.0)
                    .size(at.width, at.leading)
                    .offset(back, 0.0)
                    .offset_motion(RISE)
                    .children(words),
            )
    }
}

/// Under Reduce Motion words change in one step.
fn swapped(el: El, still: bool) -> El {
    if still { el.instant_changes() } else { el }
}

/// How many words `text` has.
pub fn count(text: &str) -> usize {
    let mut parts = Vec::new();
    split(text, true, &mut parts);
    parts
        .iter()
        .filter(|(w, ..)| w.chars().any(char::is_alphanumeric))
        .count()
}

/// What the previews say.
pub const SAMPLE: &str = "The tent is in the cellar, behind the paint. Please bring the \
    ladder back up while you are down there. The second stove still works if you hit it once. \
    Pack that too, and leave the kettle here.";

/// Seconds. How fast the made-up voice talks, and when it starts.
const WORD: f32 = 0.31;
const LEAD: f32 = 0.5;

/// A made-up take of `said`, for previews and scripted runs: what has been
/// heard `seconds` in. The last words are guesses until the next ones come.
pub fn demo(said: &str, seconds: f32) -> Heard {
    // What some words of the sample are first taken for.
    const GUESSES: [(usize, &str); 5] = [
        (5, "seller,"),
        (8, "pain."),
        (12, "latter"),
        (22, "stone"),
        (36, "cattle"),
    ];
    let words: Vec<&str> = said.split_whitespace().collect();
    let heard = (((seconds - LEAD) / WORD).max(0.0) as usize).min(words.len());
    let sure = if seconds > LEAD + WORD * (words.len() as f32 + 2.0) {
        heard
    } else {
        // Settled a few at a time, as an engine does it.
        heard.saturating_sub(2) / 3 * 3
    };
    let tail: Vec<&str> = (sure..heard)
        .map(|i| {
            GUESSES
                .iter()
                .find(|(at, _)| said == SAMPLE && *at == i && i + 1 == heard)
                .map_or(words[i], |(_, guess)| guess)
        })
        .collect();
    Heard {
        settled: words[..sure].join(" "),
        tentative: tail.join(" "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Setting = Setting {
        style: TextStyle::new(20.0, 570.0),
        width: 300.0,
        leading: 27.0,
        rows: 3,
    };

    fn heard(settled: &str, tentative: &str) -> Heard {
        Heard {
            settled: settled.into(),
            tentative: tentative.into(),
        }
    }

    fn texts(s: &Spoken) -> Vec<&str> {
        s.words.iter().map(|w| w.text.as_str()).collect()
    }

    /// More words never move the ones that were settled before them.
    #[test]
    fn lines_only_grow_at_the_end() {
        let mut s = Spoken::default();
        let mut before: Vec<usize> = Vec::new();
        let mut settled = 0;
        for i in 0..160 {
            let h = demo(SAMPLE, i as f32 * 0.1);
            s.hear(&h, AT);
            let ends = s.lines(AT);
            for (a, b) in before.iter().zip(&ends) {
                assert!(a == b || *a.min(b) >= settled, "{before:?} then {ends:?}");
            }
            settled = h.settled.split_whitespace().count();
            before = ends;
        }
        assert_eq!(texts(&s).join(" "), SAMPLE);
    }

    /// A second guess that is shorter leaves the lines where they are until
    /// the words are settled.
    #[test]
    fn a_shorter_guess_does_not_bring_the_lines_down() {
        let mut s = Spoken::default();
        s.hear(
            &heard("", "one two three four five six seven eight nine"),
            AT,
        );
        let rows = s.total(AT);
        assert!(rows > 1);
        s.hear(&heard("", "one two three"), AT);
        assert_eq!(s.total(AT), rows);
        s.hear(&heard("one two three", ""), AT);
        assert_eq!(s.total(AT), 1);
    }

    /// A word that is still being said stays the same word; another one in
    /// its place is new.
    #[test]
    fn a_growing_word_is_the_same_word() {
        let mut s = Spoken::default();
        s.take_in(&heard("", "the meet"));
        s.take_in(&heard("The", "meeting,"));
        assert_eq!(s.words[1].turn, 0);
        s.take_in(&heard("The", "matter"));
        assert_eq!((s.words[0].turn, s.words[1].turn), (0, 1));
        assert!(s.words[0].settled && !s.words[1].settled);
    }

    #[test]
    fn scripts_without_spaces_break_between_characters() {
        let s = Spoken::of("今日は、いい天気。Rust 2024版 naïve");
        assert_eq!(
            texts(&s),
            [
                "今", "日", "は、", "い", "い", "天", "気。", "Rust", "2024", "版", "naïve"
            ]
        );
        let spaced: Vec<bool> = s.words.iter().map(|w| w.spaced).collect();
        assert!(spaced[0] && !spaced[1] && spaced[8] && !spaced[9] && spaced[10]);
        let long = Spoken::of(&"天".repeat(100));
        assert!(long.lines(AT).len() > 5);
        assert!(right_to_left("مرحبا") && right_to_left("«שלום") && !right_to_left("hello"));
    }

    #[test]
    fn marks_are_not_words() {
        assert_eq!(count("Yes, really - it is."), 4);
        assert_eq!(count(""), 0);
    }

    /// A long take costs little to set again: words measured once stay so.
    #[test]
    fn an_hour_of_words_is_cheap() {
        let long = "and so on it goes ".repeat(2000);
        let mut s = Spoken::default();
        s.hear(&heard(&long, "and"), AT);
        let started = std::time::Instant::now();
        for i in 0..5 {
            s.hear(&heard(&long, &format!("and {i}")), AT);
            s.block("said", AT, Color::WHITE, false);
        }
        let each = started.elapsed().as_millis() / 5;
        assert!(each < 60, "{each} ms");
    }
}
