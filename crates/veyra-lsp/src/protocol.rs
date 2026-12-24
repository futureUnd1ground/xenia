use serde_json::Value;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread,
};

const MAX_MESSAGE: usize = 32 * 1024 * 1024;

pub fn read_message(reader: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut length = None;
    let mut line = Vec::new();
    for index in 0..32 {
        line.clear();
        let size = reader.take(4097).read_until(b'\n', &mut line)?;
        if size == 0 && index == 0 {
            return Ok(None);
        }
        if size == 0 || size > 4096 || line.last() != Some(&b'\n') {
            break;
        }
        if matches!(line.as_slice(), b"\r\n" | b"\n") {
            let length = length.filter(|&n| n <= MAX_MESSAGE).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid Content-Length")
            })?;
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            return serde_json::from_slice(&body)
                .map(Some)
                .map_err(io::Error::other);
        }
        let field = std::str::from_utf8(&line).map_err(io::Error::other)?;
        if let Some((name, value)) = field.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            if length.is_some() {
                break;
            }
            length = value.trim().parse::<usize>().ok();
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "malformed protocol headers",
    ))
}

pub fn write_message(writer: &mut impl Write, value: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(value)?;
    if body.len() > MAX_MESSAGE {
        return Err(io::Error::other("protocol message exceeds 32 MiB"));
    }
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

pub struct Process {
    child: Child,
    send: SyncSender<Value>,
    receive: Receiver<io::Result<Value>>,
    log: Receiver<String>,
}

impl Process {
    pub fn spawn(command: &[String], root: Option<&Path>) -> io::Result<Self> {
        let (program, args) = command
            .split_first()
            .ok_or_else(|| io::Error::other("empty process command"))?;
        let mut launch = Command::new(program);
        launch
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(root) = root {
            launch.current_dir(root);
        }
        let mut child = launch.spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (log_tx, log) = mpsc::sync_channel(256);
        thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut line = Vec::new();
            while reader
                .by_ref()
                .take(8192)
                .read_until(b'\n', &mut line)
                .is_ok_and(|size| size != 0)
            {
                let _ = log_tx.try_send(String::from_utf8_lossy(&line).trim_end().into());
                line.clear();
            }
        });
        let (send, input) = mpsc::sync_channel(64);
        let (output, receive) = mpsc::sync_channel(128);
        let errors = output.clone();
        thread::spawn(move || {
            while let Ok(message) = input.recv() {
                if let Err(error) = write_message(&mut stdin, &message) {
                    let _ = errors.send(Err(error));
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_message(&mut reader) {
                    Ok(Some(value)) => {
                        if output.send(Ok(value)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let _ = output.send(Err(error));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            send,
            receive,
            log,
        })
    }

    pub fn log_line(&self) -> Option<String> {
        self.log.try_recv().ok()
    }

    pub fn send(&self, value: Value) -> io::Result<()> {
        self.send
            .try_send(value)
            .map_err(|e| io::Error::other(format!("protocol writer unavailable: {e}")))
    }

    pub fn poll(&mut self) -> io::Result<Option<Value>> {
        match self.receive.try_recv() {
            Ok(value) => value.map(Some),
            Err(TryRecvError::Empty) if self.child.try_wait()?.is_none() => Ok(None),
            _ => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "protocol process exited",
            )),
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framed_utf8_roundtrip_and_bounds() {
        let mut buffer = vec![];
        let json = serde_json::json!({"text":"русский 🦀"});
        write_message(&mut buffer, &json).unwrap();
        assert_eq!(read_message(&mut buffer.as_slice()).unwrap(), Some(json));
        assert!(read_message(&mut b"Content-Length: 999999999\r\n\r\n".as_slice()).is_err());
    }
}
