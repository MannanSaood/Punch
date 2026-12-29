//! What a terminal on another computer may do to the screen here.
//!
//! Its output is not just text: terminals obey codes in it. That computer may
//! be the attacker, so only codes that are known to be harmless get through:
//! colours, the cursor, the usual modes, titles and web links. Codes that touch
//! the clipboard or the window, print, notify, or make this side reveal
//! something are dropped, and so is everything unknown.

const ESC: char = '\u{1b}';
const BEL: char = '\u{7}';
const CANCEL: [char; 2] = ['\u{18}', '\u{1a}'];
const MAX_SEQUENCE: usize = 128;
const MAX_COMMAND: usize = 2048;
const MAX_TITLE: usize = 200;

#[derive(Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    /// After ESC, with what followed so far.
    Escape(String),
    /// After ESC [
    Sequence(String),
    /// After ESC ], until it ends.
    Command(String),
    /// Something that is dropped up to its end.
    Ignored,
    /// After an ESC inside of the last two. Holds the command.
    Ending(Option<String>),
}

/// Turns the output of the other computer into text that is safe to show. Feed
/// it all output in order.
#[derive(Debug, Default)]
pub struct Filter {
    state: State,
    /// The start of a character that is not complete yet.
    partial: Vec<u8>,
}

impl Filter {
    pub fn feed(&mut self, bytes: &[u8]) -> String {
        let mut pending = std::mem::take(&mut self.partial);
        pending.extend_from_slice(bytes);
        let mut shown = String::with_capacity(pending.len());
        let mut rest = pending.as_slice();
        loop {
            match std::str::from_utf8(rest) {
                Ok(text) => {
                    text.chars().for_each(|it| self.accept(it, &mut shown));
                    return shown;
                }
                Err(error) => {
                    let (valid, broken) = rest.split_at(error.valid_up_to());
                    let valid = std::str::from_utf8(valid).unwrap_or_default();
                    valid.chars().for_each(|it| self.accept(it, &mut shown));
                    let Some(length) = error.error_len() else {
                        self.partial = broken.to_vec();
                        return shown;
                    };
                    self.accept(char::REPLACEMENT_CHARACTER, &mut shown);
                    rest = &broken[length..];
                }
            }
        }
    }

    fn accept(&mut self, it: char, shown: &mut String) {
        // The short forms of the codes below, which end whatever came before.
        if ('\u{80}'..='\u{9f}').contains(&it) {
            self.state = match it {
                '\u{9b}' => State::Sequence(String::new()),
                '\u{9d}' => State::Command(String::new()),
                '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => State::Ignored,
                _ => State::Text,
            };
            return;
        }
        if CANCEL.contains(&it) {
            self.state = State::Text;
            return;
        }
        self.state = match std::mem::take(&mut self.state) {
            State::Text => match it {
                ESC => State::Escape(String::new()),
                '\u{7}'..='\u{f}' => {
                    shown.push(it);
                    State::Text
                }
                it if it.is_control() => State::Text,
                it => {
                    shown.push(it);
                    State::Text
                }
            },
            State::Escape(before) => escape(before, it, shown),
            State::Sequence(mut sequence) => match it {
                ESC => State::Escape(String::new()),
                ' '..='?' if sequence.len() < MAX_SEQUENCE => {
                    sequence.push(it);
                    State::Sequence(sequence)
                }
                '@'..='~' => {
                    if let Some(sequence) = harmless_part(&sequence, it) {
                        shown.extend([ESC, '[']);
                        shown.push_str(&sequence);
                        shown.push(it);
                    }
                    State::Text
                }
                _ => State::Text,
            },
            State::Command(mut command) => match it {
                BEL => {
                    show_command(&command, shown);
                    State::Text
                }
                ESC => State::Ending(Some(command)),
                it if it.is_control() || command.len() >= MAX_COMMAND => State::Ignored,
                it => {
                    command.push(it);
                    State::Command(command)
                }
            },
            State::Ignored => match it {
                BEL => State::Text,
                ESC => State::Ending(None),
                _ => State::Ignored,
            },
            State::Ending(command) => match (it, command) {
                ('\\', Some(command)) => {
                    show_command(&command, shown);
                    State::Text
                }
                ('\\', None) => State::Text,
                (ESC, _) => State::Escape(String::new()),
                (it, _) => escape(String::new(), it, shown),
            },
        };
    }
}

fn escape(mut before: String, it: char, shown: &mut String) -> State {
    match it {
        ESC => return State::Escape(String::new()),
        '[' if before.is_empty() => return State::Sequence(String::new()),
        ']' if before.is_empty() => return State::Command(String::new()),
        // Device control, application and private strings, and an old title.
        'P' | 'X' | '^' | '_' | 'k' if before.is_empty() => return State::Ignored,
        ' '..='/' if before.len() < 2 => {
            before.push(it);
            return State::Escape(before);
        }
        _ => {}
    }
    let harmless = match before.as_str() {
        "" => "6789=>DEHMNOcno|}~".contains(it),
        // Character sets, and a test pattern.
        "(" | ")" | "*" | "+" | "-" | "." | "/" => it.is_ascii_alphanumeric(),
        "#" => "34568".contains(it),
        _ => false,
    };
    if harmless {
        shown.push(ESC);
        shown.push_str(&before);
        shown.push(it);
    }
    State::Text
}

fn sequence_is_harmless(sequence: &str, last: char) -> bool {
    let values = sequence.trim_end_matches(|it| (' '..='/').contains(&it));
    let extra = &sequence[values.len()..];
    if values.contains(|it| (' '..='/').contains(&it)) {
        return false;
    }
    let private = values.starts_with(['<', '=', '>', '?']);
    if private {
        // Erasing, the version of the terminal, and questions about modes. The
        // others change what keys send, or save modes for later.
        return match (extra, last) {
            ("", 'J' | 'K') | ("$", 'p') => values.starts_with('?'),
            ("", 'c') => values.starts_with(['>', '=']),
            _ => false,
        };
    }
    match (extra, last) {
        // Inserting instead of overwriting. Mode 2 would lock the keyboard.
        ("", 'h' | 'l') => values == "4",
        // Moving, erasing, inserting, colours, margins, and questions about the
        // cursor and the type of the terminal. Not among them: the size and
        // title of the window (t), printing (i), tests (y) and clearing the tab
        // stops (g), which cannot be undone everywhere.
        ("", '@'..='Z' | '`' | 'a'..='f' | 'm' | 'n' | 'r' | 's' | 'u') => true,
        // The shape of the cursor, a soft reset, and questions about modes.
        (" ", 'q') | ("!", 'p') | ("\"", 'q') | ("$", 'p') => true,
        // Filling, copying and erasing rectangles.
        ("$", 'r' | 't' | 'v' | 'x' | 'z' | '{') => true,
        // Among them: a checksum of what is on the screen.
        _ => false,
    }
}

/// Private modes that programs need, and that [`RESTORE`] can undo. Not among
/// them: anything that changes what keys send, which could hide the key for
/// leaving; anything that makes the terminal report by itself; and the
/// emulation of other terminals, which would not understand `RESTORE`.
const MODES: [u16; 24] = [
    1, 5, 6, 7, 12, 25, 45, 47, 66, 69, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 1015, 1016, 1047,
    1048, 1049, 2004, 2026,
];

/// The part of a sequence that may be shown, or nothing.
fn harmless_part(sequence: &str, last: char) -> Option<String> {
    let Some(modes) = sequence
        .strip_prefix('?')
        .filter(|_| matches!(last, 'h' | 'l'))
    else {
        return sequence_is_harmless(sequence, last).then(|| sequence.to_string());
    };
    // As numbers, because terminals read 09001 as 9001.
    let modes = modes.split(';').filter_map(|mode| mode.parse::<u16>().ok());
    let known: Vec<_> = modes
        .filter(|mode| MODES.contains(mode))
        .map(|mode| mode.to_string())
        .collect();
    (!known.is_empty()).then(|| format!("?{}", known.join(";")))
}

fn show_command(command: &str, shown: &mut String) {
    let (number, value) = command.split_once(';').unwrap_or((command, ""));
    let title;
    let value = match number {
        "0" | "1" | "2" => {
            title = value.chars().take(MAX_TITLE).collect::<String>();
            title.as_str()
        }
        "8" => {
            let address = value.split_once(';').map_or("", |(_, address)| address);
            let harmless = ["https://", "http://", "mailto:"];
            if !address.is_empty() && !harmless.iter().any(|it| address.starts_with(it)) {
                return;
            }
            value
        }
        // Colours, and marks around the prompt.
        "4" | "10" | "11" | "12" | "17" | "19" | "104" | "110" | "111" | "112" | "117" | "119"
        | "133" => value,
        _ => return,
    };
    shown.extend([ESC, ']']);
    shown.push_str(number);
    if command.contains(';') {
        shown.push(';');
        shown.push_str(value);
    }
    shown.push(BEL);
}

/// Undo what a program may have left switched on when its terminal ended.
///
/// In this order: a soft reset, the second screen, the modes, the margins, the
/// keypad, the character set, the colours, an open link, and the shape of the
/// cursor. Leaving the second screen and some of the modes move the cursor, so
/// its place is kept: once for each screen.
pub const RESTORE: &str =
    "\u{1b}[!p\u{1b}7\u{1b}[?2026l\u{1b}[?1049l\u{1b}[?1047l\u{1b}[?47l\u{1b}7\
     \u{1b}[?1000l\u{1b}[?1002l\u{1b}[?1003l\u{1b}[?1004l\u{1b}[?1005l\u{1b}[?1006l\
     \u{1b}[?1007l\u{1b}[?1015l\u{1b}[?1016l\u{1b}[?2004l\
     \u{1b}[?1l\u{1b}[?5l\u{1b}[?6l\u{1b}[?45l\u{1b}[?66l\u{1b}[?69l\u{1b}[?7h\u{1b}[4l\
     \u{1b}[r\u{1b}>\u{1b}(B\u{f}\u{1b}8\u{1b}[0m\u{1b}]8;;\u{7}\
     \u{1b}]104\u{7}\u{1b}]110\u{7}\u{1b}]111\u{7}\u{1b}]112\u{7}\u{1b}]117\u{7}\
     \u{1b}]119\u{7}\u{1b}[0 q\u{1b}[?12l\u{1b}[?25h";

/// Used by the fuzzers: the same comes out however the output is cut, and what
/// comes out is let through unchanged when it is filtered again.
#[cfg(any(test, feature = "fuzzing"))]
pub fn fuzz_filter(data: &[u8]) {
    let whole = Filter::default().feed(data);
    let mut filter = Filter::default();
    let pieces: String = data.chunks(1).map(|it| filter.feed(it)).collect();
    assert_eq!(whole, pieces);
    assert_eq!(whole, Filter::default().feed(whole.as_bytes()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(text: &str) -> String {
        Filter::default().feed(text.as_bytes())
    }

    #[test]
    fn what_programs_need_gets_through() {
        for text in [
            "plain, ünïcödé 😀\r\n\ttab\u{8}\u{7}",
            "\u{1b}[31;1mred\u{1b}[0m \u{1b}[38;2;1;2;3m",
            "\u{1b}[?1049h\u{1b}[2J\u{1b}[H\u{1b}[?25l\u{1b}[?2004h\u{1b}[6n\u{1b}[c",
            "\u{1b}[2 q\u{1b}[!p\u{1b}(B\u{1b}=\u{1b}7\u{1b}8\u{1b}M",
            "\u{1b}]0;title\u{7}\u{1b}]11;?\u{7}",
            "\u{1b}]8;;https://example.com\u{7}link\u{1b}]8;;\u{7}",
        ] {
            assert_eq!(whole(text), text);
        }
        assert_eq!(whole("\u{1b}]2;x\u{1b}\\y"), "\u{1b}]2;x\u{7}y");
    }

    #[test]
    fn what_could_harm_does_not() {
        for text in [
            "\u{1b}]52;c;aGk=\u{7}",         // write the clipboard
            "\u{1b}]52;c;?\u{1b}\\",         // read it
            "\u{9d}52;c;aGk=\u{9c}",         // the same, in one character
            "\u{1b}[21t",                    // tell the title
            "\u{1b}[8;1;1t",                 // change the size
            "\u{1b}[>q",                     // tell the name
            "\u{1b}[1;1;1;1;1;1*y",          // a checksum of the screen
            "\u{1b}[5i",                     // print
            "\u{1b}[?9001h",                 // other codes for keys
            "\u{1b}[?09001h",                // the same number
            "\u{1b}[?9001;09001h",           // twice
            "\u{1b}[>1u",                    // more other codes for keys
            "\u{1b}[=31;1u",                 // the same
            "\u{1b}[>4;2m",                  // and more
            "\u{1b}[2h",                     // lock the keyboard
            "\u{1b}[?2l",                    // become an older terminal
            "\u{1b}[?38h",                   // or another one
            "\u{1b}[?9h",                    // report clicks in an old way
            "\u{1b}[?2031h\u{1b}[?2048h",    // report by itself
            "\u{1b}[?1049s\u{1b}[?1049r",    // save modes for later
            "\u{5}",                         // answerback
            "\u{1b}P+q544e\u{1b}\\",         // read settings
            "\u{1b}_Gf=100;AAAA\u{1b}\\",    // pictures
            "\u{1b}]1337;File=:AAAA\u{7}",   // a download
            "\u{1b}]9;hello\u{7}",           // a notification
            "\u{1b}]8;;file:///etc/x\u{7}",  // a link to a file
            "\u{1b}]777;notify;a;b\u{1b}\\", // another notification
        ] {
            assert_eq!(whole(&format!("a{text}b")), "ab", "{text:?}");
        }
    }

    #[test]
    fn every_mode_that_gets_through_can_be_undone() {
        for mode in MODES {
            let undone = [format!("\u{1b}[?{mode}l"), format!("\u{1b}[?{mode}h")];
            // 1048 only keeps the place of the cursor.
            let known = undone.iter().any(|it| RESTORE.contains(it)) || mode == 1048;
            assert!(known, "{mode}");
        }
        assert_eq!(whole(RESTORE), RESTORE);
        assert_eq!(
            whole("\u{1b}[?1000;9001;1006h\u{1b}[?;1l"),
            "\u{1b}[?1000;1006h\u{1b}[?1l"
        );
    }

    #[test]
    fn hiding_one_code_in_another_does_not_help() {
        for text in [
            "\u{1b}]0;\u{1b}]52;c;aGk=\u{7}",
            "\u{1b}[\u{1b}]52;c;aGk=\u{7}",
            "\u{1b}P\u{1b}]52;c;aGk=\u{7}",
            "\u{1b}\u{1b}]52;c;aGk=\u{7}",
            "\u{1b}]0;x\u{9d}52;c;aGk=\u{7}",
            "\u{1b}[1\u{18}\u{1b}]52;c;aGk=\u{7}",
        ] {
            assert!(!whole(text).contains("52"), "{text:?}");
        }
        let long = format!("\u{1b}]0;{}\u{7}after", "x".repeat(MAX_COMMAND * 2));
        assert_eq!(whole(&long), "after");
    }

    #[test]
    fn the_result_does_not_depend_on_how_the_output_is_cut() {
        let text = "ü\u{1b}[31m€\u{1b}]0;tï\u{7}\u{1b}]52;c;x\u{7}😀\u{1b}[21tend\u{1b}(B";
        let expected = whole(text);
        for size in 1..7 {
            let mut filter = Filter::default();
            let parts = text.as_bytes().chunks(size);
            let shown: String = parts.map(|part| filter.feed(part)).collect();
            assert_eq!(shown, expected, "in parts of {size}");
        }
        assert_eq!(
            Filter::default().feed(b"a\x9b31mb\xff"),
            "a\u{fffd}31mb\u{fffd}"
        );
    }

    #[test]
    fn random_output_never_contains_a_forbidden_code() {
        let pieces = [
            "\u{1b}", "[", "]", "P", "52;", "c;", "?", "\u{7}", "\\", "\u{9d}", "\u{9b}", "\u{9c}",
            "21", "t", ">", "q", "\u{18}", "k", "_", "x", "\u{1a}", "8;;", "file:", "*", "y",
        ];
        for _ in 0..20_000 {
            let text: String = (0..rand::random_range(1..14))
                .map(|_| pieces[rand::random_range(0..pieces.len())])
                .collect();
            let shown = whole(&text);
            for forbidden in [
                "\u{1b}]52",
                "\u{1b}P",
                "\u{1b}_",
                "\u{1b}k",
                "\u{1b}[21t",
                "\u{1b}[>q",
            ] {
                assert!(!shown.contains(forbidden), "{text:?} became {shown:?}");
            }
            assert!(!shown.contains(|it| ('\u{80}'..='\u{9f}').contains(&it)));
            // What was let through is let through again, unchanged.
            assert_eq!(whole(&shown), shown, "{text:?}");
        }
    }

    #[test]
    fn random_sequences_come_out_harmless() {
        let pieces: [&[u8]; 24] = [
            b"\x1b",
            b"[",
            b"]",
            b"?",
            b";",
            b"0",
            b"52",
            b"9001",
            b"h",
            b"l",
            b"m",
            b"H",
            b"P",
            b"\\",
            b"\x07",
            b"\x9b",
            b"\xc2\x9b",
            b"\xe2\x82",
            b"\xac",
            b"text",
            b"\r\n",
            b"5i",
            b"\x18",
            b" q",
        ];
        for _ in 0..20_000 {
            let count = rand::random_range(1..12);
            let data: Vec<&[u8]> = (0..count)
                .map(|_| pieces[rand::random_range(0..pieces.len())])
                .collect();
            fuzz_filter(&data.concat());
        }
    }
}
