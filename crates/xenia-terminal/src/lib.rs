use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{self, Read, Write},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
};

pub use vt100::Color as TerminalColor;

pub struct TerminalRun {
    pub column: u16,
    pub width: u16,
    pub text: String,
    pub foreground: TerminalColor,
    pub background: TerminalColor,
    pub inverse: bool,
}

pub struct Terminal {
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    screen: vt100::Parser,
    input: SyncSender<Vec<u8>>,
    output: Receiver<Vec<u8>>,
    size: (u16, u16),
    exit_status: Option<portable_pty::ExitStatus>,
}

impl Terminal {
    pub fn open(root: &Path, rows: u16, cols: u16) -> io::Result<Self> {
        Self::spawn(root, rows, cols, CommandBuilder::new_default_prog())
    }

    pub fn run(root: &Path, rows: u16, cols: u16, args: &[String]) -> io::Result<Self> {
        let (program, arguments) = args
            .split_first()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Empty terminal command"))?;
        let mut command = CommandBuilder::new(program);
        command.args(arguments);
        Self::spawn(root, rows, cols, command)
    }

    fn spawn(root: &Path, rows: u16, cols: u16, mut command: CommandBuilder) -> io::Result<Self> {
        let pair = native_pty_system()
            .openpty(size(rows, cols))
            .map_err(io::Error::other)?;
        let mut read = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let mut write = pair.master.take_writer().map_err(io::Error::other)?;
        command.cwd(root);
        command.env("TERM", "xterm-256color");
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;
        drop(pair.slave);
        let (output_tx, output) = mpsc::sync_channel(64);
        let (input, input_rx) = mpsc::sync_channel::<Vec<u8>>(64);
        thread::spawn(move || {
            let mut buffer = [0; 8192];
            while let Ok(n) = read.read(&mut buffer) {
                if n == 0 || output_tx.send(buffer[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            while let Ok(bytes) = input_rx.recv() {
                if write.write_all(&bytes).and_then(|_| write.flush()).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            master: pair.master,
            child,
            input,
            output,
            size: (rows, cols),
            screen: vt100::Parser::new(rows, cols, 1000),
            exit_status: None,
        })
    }

    pub fn send(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.input
            .try_send(bytes)
            .map_err(|error| io::Error::other(format!("terminal write: {error}")))
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for _ in 0..64 {
            let Ok(bytes) = self.output.try_recv() else {
                break;
            };
            self.screen.process(&bytes);
            changed = true;
        }
        if self.exit_status.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
        {
            self.exit_status = Some(status);
            changed = true;
        }
        changed
    }

    pub fn exit_status(&self) -> Option<&portable_pty::ExitStatus> {
        self.exit_status.as_ref()
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        if self.size == (rows, cols) {
            return;
        }
        if self.master.resize(size(rows, cols)).is_ok() {
            self.screen.screen_mut().set_size(rows, cols);
            self.size = (rows, cols);
        }
    }

    pub fn runs(&self, row: u16) -> Vec<TerminalRun> {
        let screen = self.screen.screen();
        let mut runs: Vec<TerminalRun> = Vec::new();
        for column in 0..self.size.1 {
            let Some(cell) = screen.cell(row, column) else {
                break;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let foreground = cell.fgcolor();
            let background = cell.bgcolor();
            let inverse = cell.inverse();
            let width = if cell.is_wide() { 2 } else { 1 };
            let text = if cell.contents().is_empty() {
                " "
            } else {
                cell.contents()
            };
            if let Some(run) = runs.last_mut()
                && (run.foreground, run.background, run.inverse)
                    == (foreground, background, inverse)
            {
                run.text.push_str(text);
                run.width += width;
            } else {
                runs.push(TerminalRun {
                    column,
                    width,
                    text: text.into(),
                    foreground,
                    background,
                    inverse,
                });
            }
        }
        if let Some(run) = runs.last_mut()
            && run.background == TerminalColor::Default
            && !run.inverse
        {
            run.text.truncate(run.text.trim_end_matches(' ').len());
        }
        runs
    }

    pub fn scrollback(&mut self, offset: isize) {
        let screen = self.screen.screen_mut();
        screen.set_scrollback(screen.scrollback().saturating_add_signed(offset));
    }

    pub fn contents(&self) -> String {
        self.screen.screen().contents()
    }
    pub fn cursor(&self) -> Option<(u16, u16)> {
        let screen = self.screen.screen();
        (self.exit_status.is_none() && !screen.hide_cursor() && screen.scrollback() == 0)
            .then(|| screen.cursor_position())
    }
    pub fn paste(&self, text: &str) -> io::Result<()> {
        let bytes = if self.screen.screen().bracketed_paste() {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.as_bytes().to_vec()
        };
        self.send(bytes)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if self.exit_status.is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

fn size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}
