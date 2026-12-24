mod console;
mod input;
mod scene;

use input::Input;
use std::{
    io::{self, IsTerminal, Read, Write},
    sync::mpsc,
    time::Duration,
};
use xenia_editor::{Editor, Effect, Key};

const ESC: &str = "\x1b[";

struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = write!(io::stdout(), "{ESC}0m{ESC}?25h{ESC}?2004l{ESC}?1049l");
    }
}

fn draw(editor: &mut Editor, width: usize, height: usize) -> io::Result<()> {
    let output = scene::render(editor, width, height);
    let mut stdout = io::stdout().lock();
    stdout.write_all(output.as_bytes())?;
    stdout.flush()
}

pub fn run(mut editor: Editor) -> io::Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other("TUI requires an interactive terminal"));
    }
    let _raw = console::Raw::enter()?;
    let _screen = Screen;
    print!("{ESC}?1049h{ESC}?2004h{ESC}?25l");
    let (tx, rx) = mpsc::sync_channel(32);
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        let mut stdin = io::stdin().lock();
        while let Ok(n) = stdin.read(&mut buffer) {
            if n == 0 || tx.send(buffer[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut pending = Vec::new();
    let mut clipboard = String::new();
    let mut current_size = (0, 0);
    loop {
        let event = rx.recv_timeout(Duration::from_millis(28));
        let ended = matches!(event, Err(mpsc::RecvTimeoutError::Disconnected));
        let flush = event.is_err();
        let mut repaint = !flush;
        if let Ok(bytes) = event {
            pending.extend(bytes);
        }
        if pending.len() > 8 * 1024 * 1024 {
            pending.clear();
        }
        while let Some(event) = input::parse(&mut pending, flush) {
            repaint = true;
            let effect = match event {
                Input::Key(key) => editor.key(key).1,
                Input::Paste(text) => {
                    editor.paste(&text);
                    None
                }
                Input::Text(text) => {
                    let mut chars = text.chars();
                    let first = chars.next().unwrap();
                    let key = if first.is_ascii_uppercase() {
                        Key {
                            name: first.to_ascii_lowercase().to_string(),
                            shift: true,
                            ctrl: false,
                            alt: false,
                        }
                    } else {
                        Key::plain(if text == " " { "space" } else { &text })
                    };
                    let (handled, effect) = editor.key(key);
                    if !handled {
                        editor.text(&text);
                    }
                    effect
                }
            };
            match effect {
                Some(Effect::Quit) => {
                    editor.shutdown();
                    return Ok(());
                }
                Some(Effect::Copy(text)) => clipboard = text,
                Some(Effect::Paste) => editor.paste(&clipboard),
                None => {}
            }
        }
        if flush && pending.len() > 1 && pending[0] == 27 && !pending.starts_with(b"\x1b[200~") {
            pending.clear();
        }
        repaint |= editor.update();
        if editor.should_quit() {
            editor.shutdown();
            return Ok(());
        }
        let size = console::size();
        if repaint || size != current_size {
            draw(&mut editor, size.0, size.1)?;
            current_size = size;
        }
        if ended {
            editor.shutdown();
            return Ok(());
        }
    }
}
