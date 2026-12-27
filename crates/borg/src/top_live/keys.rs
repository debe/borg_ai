//! The keys of the live screen. A byte at a time, so that an arrow whose bytes arrive in several reads is
//! still one key: only an Esc that nothing follows within `ESC_WAIT` is the Esc key. What it does not know
//! it ignores, whole sequences included, and Ctrl-C always quits.

use std::time::{Duration, Instant};

/// Baseline: the longest pause within one key's bytes, over a slow connection too; also how long the Esc
/// key takes to quit.
const ESC_WAIT: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    /// What is shown is due to be read again.
    Refresh,
    /// The window changed, or a signal came: draw the same again.
    Redraw,
    Quit,
    /// Open or close the jobs-only view.
    Jobs,
    Scroll(Scroll),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scroll {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

/// The digits of a sequence so far: only a single one means a key here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Param {
    None,
    One(u8),
    Other,
}

/// What the last bytes began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Held {
    #[default]
    Nothing,
    Esc,
    /// `ESC O`: a cursor key of a terminal in application mode.
    Ss3,
    /// `ESC [`
    Csi(Param),
    /// A terminal's report (`ESC ]`, `ESC P`, ...), up to its BEL or the next `ESC`.
    Report,
}

/// Bytes into actions, without a clock or a terminal.
#[derive(Debug, Default)]
struct Parser(Held);

impl Parser {
    fn feed(&mut self, byte: u8) -> Option<Action> {
        let held = std::mem::take(&mut self.0);
        match (byte, held) {
            (0x03, _) => return Some(Action::Quit),
            (0x1b, _) => self.0 = Held::Esc,
            (_, Held::Nothing) => return plain(byte),
            (_, Held::Esc) => self.0 = introduced(byte),
            (_, Held::Ss3) => return cursor(byte),
            (_, Held::Csi(param)) => return self.csi(param, byte),
            (0x07, Held::Report) => {}
            (_, Held::Report) => self.0 = held,
        }
        None
    }

    fn csi(&mut self, param: Param, byte: u8) -> Option<Action> {
        match (byte, param) {
            // Protocol: parameter and intermediate bytes; anything above ends the sequence (ECMA-48).
            (0x20..=0x3f, _) => {
                self.0 = Held::Csi(if param == Param::None { Param::One(byte) } else { Param::Other });
                None
            }
            (b'~', Param::One(digit)) => numbered(digit),
            (_, Param::None) => cursor(byte),
            _ => None,
        }
    }

    /// Nothing followed: a lone Esc is the key, a sequence cut short is none.
    fn expire(&mut self) -> Option<Action> {
        (std::mem::take(&mut self.0) == Held::Esc).then_some(Action::Quit)
    }
}

fn plain(byte: u8) -> Option<Action> {
    match byte {
        b'q' | b'Q' => Some(Action::Quit),
        b'j' | b'J' => Some(Action::Jobs),
        _ => None,
    }
}

fn introduced(byte: u8) -> Held {
    match byte {
        b'[' => Held::Csi(Param::None),
        b'O' => Held::Ss3,
        b']' | b'P' | b'X' | b'^' | b'_' => Held::Report,
        _ => Held::Nothing,
    }
}

fn cursor(byte: u8) -> Option<Action> {
    let by = match byte {
        b'A' => Scroll::Up,
        b'B' => Scroll::Down,
        b'H' => Scroll::Home,
        b'F' => Scroll::End,
        _ => return None,
    };
    Some(Action::Scroll(by))
}

/// `ESC [ digit ~`; Home and End have two numbers, by terminal.
fn numbered(digit: u8) -> Option<Action> {
    let by = match digit {
        b'1' | b'7' => Scroll::Home,
        b'4' | b'8' => Scroll::End,
        b'5' => Scroll::PageUp,
        b'6' => Scroll::PageDown,
        _ => return None,
    };
    Some(Action::Scroll(by))
}

enum Input {
    Byte(u8),
    Nothing,
    Interrupted,
    /// The terminal is gone.
    Gone,
}

pub(super) struct Keys {
    /// Whether the terminal hands over single keys; without, nothing is read.
    on: bool,
    parser: Parser,
    /// When the last byte came.
    last: Instant,
}

impl Keys {
    pub fn new(on: bool) -> Self {
        Self { on, parser: Parser::default(), last: Instant::now() }
    }

    /// The next key that means something, or that `due` came first. Bytes already there are read before
    /// the time is looked at, so a slow frame does not tear a sequence apart.
    pub fn next(&mut self, due: Instant) -> Action {
        if !self.on {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            return Action::Refresh;
        }
        loop {
            if let Some(action) = self.wait(due) {
                return action;
            }
            if Instant::now() >= due {
                return Action::Refresh;
            }
        }
    }

    /// What one byte means, or its absence until `due` or, within a sequence, for `ESC_WAIT`.
    fn wait(&mut self, due: Instant) -> Option<Action> {
        let until = if self.parser.0 == Held::Nothing { due } else { due.min(self.last + ESC_WAIT) };
        let input = read(until.saturating_duration_since(Instant::now()));
        self.take(&input, Instant::now())
    }

    fn take(&mut self, input: &Input, now: Instant) -> Option<Action> {
        match *input {
            Input::Byte(byte) => {
                self.last = now;
                self.parser.feed(byte)
            }
            Input::Nothing if self.parser.0 != Held::Nothing && now.saturating_duration_since(self.last) >= ESC_WAIT => self.parser.expire(),
            Input::Nothing => None,
            Input::Interrupted => Some(Action::Redraw),
            Input::Gone => Some(Action::Quit),
        }
    }
}

/// One byte of the terminal, waiting at most `wait` for it.
fn read(wait: Duration) -> Input {
    let mut fd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    // Rounded up, so that the last fraction of a millisecond is slept and not spun away.
    let ms = libc::c_int::try_from(wait.as_micros().div_ceil(1000)).unwrap_or(libc::c_int::MAX);
    // SAFETY: `fd` is one live, initialised `pollfd` and nfds is 1, so poll touches only that struct.
    match unsafe { libc::poll(&raw mut fd, 1, ms) } {
        0 => return Input::Nothing,
        ready if ready < 0 => return Input::Interrupted,
        _ => {}
    }
    let mut byte = 0_u8;
    // SAFETY: `byte` is live and writable for the one byte asked for.
    let n = unsafe { libc::read(0, (&raw mut byte).cast(), 1) };
    match n {
        1 => Input::Byte(byte),
        _ if fd.revents & (libc::POLLHUP | libc::POLLERR) != 0 => Input::Gone,
        _ => Input::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The actions of `bytes`, then of the silence after them.
    fn typed(bytes: &[u8]) -> (Vec<Action>, Option<Action>) {
        let mut parser = Parser::default();
        let actions = bytes.iter().filter_map(|&b| parser.feed(b)).collect();
        (actions, parser.expire())
    }

    #[test]
    fn each_terminals_sequence_for_a_key_scrolls() {
        let keys: [(&[&str], Scroll); 6] = [
            (&["\x1b[A", "\x1bOA"], Scroll::Up),
            (&["\x1b[B", "\x1bOB"], Scroll::Down),
            (&["\x1b[5~"], Scroll::PageUp),
            (&["\x1b[6~"], Scroll::PageDown),
            (&["\x1b[H", "\x1bOH", "\x1b[1~", "\x1b[7~"], Scroll::Home),
            (&["\x1b[F", "\x1bOF", "\x1b[4~", "\x1b[8~"], Scroll::End),
        ];
        for (sequences, by) in keys {
            for sequence in sequences {
                assert_eq!(typed(sequence.as_bytes()), (vec![Action::Scroll(by)], None), "{sequence:?}");
            }
        }
        let held = typed(b"\x1b[B\x1b[Bj\x1b[A").0;
        assert_eq!(held, [Action::Scroll(Scroll::Down), Action::Scroll(Scroll::Down), Action::Jobs, Action::Scroll(Scroll::Up)]);
    }

    /// A slow connection may split what a key sends.
    #[test]
    fn the_bytes_of_a_key_may_come_with_pauses_but_not_with_too_long_ones() {
        let begun = Instant::now();
        let down = Some(Action::Scroll(Scroll::Down));
        // Each byte comes after this pause, in which nothing is read, and so does the silence at the end.
        let typed = |pause: Duration| {
            let (mut keys, mut now) = (Keys { on: true, parser: Parser::default(), last: begun }, begun);
            let inputs = b"\x1b[B".iter().flat_map(|&byte| [Input::Byte(byte), Input::Nothing]);
            let mut acts = Vec::new();
            for input in inputs {
                if matches!(input, Input::Nothing) {
                    now += pause;
                }
                acts.push(keys.take(&input, now));
            }
            acts
        };
        assert_eq!(typed(ESC_WAIT - Duration::from_millis(1)), [None, None, None, None, down, None]);
        assert_eq!(typed(ESC_WAIT), [None, Some(Action::Quit), None, None, None, None], "a lone Esc, and two bytes that mean nothing");
    }

    #[test]
    fn only_q_ctrl_c_and_an_esc_nothing_follows_quit() {
        for quits in ["q", "Q", "\x03", "\x1b[\x03"] {
            assert_eq!(typed(quits.as_bytes()), (vec![Action::Quit], None), "{quits:?}");
        }
        for lone in ["\x1b", "\x1b\x1b", "\x1b[\x1b"] {
            assert_eq!(typed(lone.as_bytes()), (vec![], Some(Action::Quit)), "{lone:?}");
        }
    }

    #[test]
    fn an_unknown_or_unfinished_sequence_does_nothing() {
        let unknown = [
            "x",
            "\r",
            "\u{e9}",
            "\x1bq",
            "\x1bj",
            "\x1b[C",
            "\x1b[Z",
            "\x1b[3~",
            "\x1b[15~",
            "\x1b[1;5A",
            "\x1b[?1;2c",
            "\x1b[200~",
            "\x1bOP",
            "\x1b[",
            "\x1bO",
            "\x1b[5",
            "\x1b]11;rgb:q/j\x07",
            "\x1bPq#0\x1b\\",
            "\x1b]q",
        ];
        for sequence in unknown {
            assert_eq!(typed(sequence.as_bytes()), (vec![], None), "{sequence:?}");
            let next = [sequence.as_bytes(), b"\x1b[A"].concat();
            assert_eq!(typed(&next).0, [Action::Scroll(Scroll::Up)], "the key after {sequence:?}");
        }
    }
}
