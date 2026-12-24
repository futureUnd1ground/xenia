use xenia_editor::Key;

pub enum Input {
    Key(Key),
    Text(String),
    Paste(String),
}

fn key(name: &str, modifier: u8) -> Input {
    Input::Key(Key {
        name: name.into(),
        ctrl: modifier & 4 != 0,
        alt: modifier & 2 != 0,
        shift: modifier & 1 != 0,
    })
}

pub fn parse(buffer: &mut Vec<u8>, flush: bool) -> Option<Input> {
    let first = *buffer.first()?;
    let (consumed, input) = match first {
        27 if buffer.starts_with(b"\x1b[200~") => {
            let end = buffer
                .windows(6)
                .skip(6)
                .position(|w| w == b"\x1b[201~")
                .map(|i| i + 6)?;
            (
                end + 6,
                Input::Paste(String::from_utf8_lossy(&buffer[6..end]).into_owned()),
            )
        }
        27 if buffer.starts_with(b"\x1b[") => {
            let (end, &final_byte) = buffer
                .iter()
                .enumerate()
                .skip(2)
                .find(|&(_, b)| (0x40..=0x7e).contains(b))?;
            let args = std::str::from_utf8(&buffer[2..end]).unwrap_or("");
            let mut parts = args.split(';');
            let first_arg = parts.next().unwrap_or("");
            let modifier = parts
                .next()
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(1)
                .saturating_sub(1);
            let name = match (final_byte, first_arg) {
                (b'A', _) => "up",
                (b'B', _) => "down",
                (b'C', _) => "right",
                (b'D', _) => "left",
                (b'H', _) | (b'~', "1" | "7") => "home",
                (b'F', _) | (b'~', "4" | "8") => "end",
                (b'~', "3") => "delete",
                (b'~', "5") => "page-up",
                (b'~', "6") => "page-down",
                (b'~', "11") => "f1",
                (b'~', "12") => "f2",
                (b'~', "14") => "f4",
                (b'~', "24") => "f12",
                (b'~', "13") => "f3",
                (b'~', "15") => "f5",
                (b'~', "17") => "f6",
                (b'~', "18") => "f7",
                (b'~', "21") => "f10",
                (b'~', "19") => "f8",
                (b'~', "20") => "f9",
                (b'~', "23") => "f11",
                (b'Z', _) => "tab",
                _ => "unknown",
            };
            (end + 1, key(name, modifier | u8::from(final_byte == b'Z')))
        }
        27 if buffer.starts_with(b"\x1bO") => {
            let name = match *buffer.get(2)? {
                b'P' => "f1",
                b'Q' => "f2",
                b'R' => "f3",
                b'S' => "f4",
                b'H' => "home",
                b'F' => "end",
                b'A' => "up",
                b'B' => "down",
                b'C' => "right",
                b'D' => "left",
                _ => "unknown",
            };
            (3, key(name, 0))
        }
        27 if buffer.len() == 1 && !flush => return None,
        27 if buffer.get(1).is_some_and(u8::is_ascii_alphabetic) => (
            2,
            key(&(buffer[1] as char).to_ascii_lowercase().to_string(), 2),
        ),
        27 => (1, key("escape", 0)),
        9 => (1, key("tab", 0)),
        10 | 13 => (1, key("enter", 0)),
        127 | 8 => (1, key("backspace", 0)),
        0 => (1, key("space", 4)),
        1..=26 => (1, key(&((first + b'a' - 1) as char).to_string(), 4)),
        28 => (1, key("\\", 4)),
        29..=31 => (1, key("unknown", 0)),
        _ => {
            let bytes = match first {
                0..=127 => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => 1,
            };
            if buffer.len() < bytes {
                return None;
            }
            (
                bytes,
                Input::Text(String::from_utf8_lossy(&buffer[..bytes]).into_owned()),
            )
        }
    };
    buffer.drain(..consumed);
    Some(input)
}
