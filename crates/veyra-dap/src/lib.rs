use serde_json::{Value, json};
use std::{io, path::Path};
use veyra_lsp::protocol::Process;

pub struct Debugger {
    process: Process,
    next_seq: u64,
    pub thread: Option<u64>,
}

impl Debugger {
    pub fn start(adapter: &[String], root: &Path) -> io::Result<Self> {
        let mut debugger = Self {
            process: Process::spawn(adapter, Some(root))?,
            next_seq: 1,
            thread: None,
        };
        debugger.request(
            "initialize",
            json!({
                "clientID":"veyra","clientName":"Veyra","adapterID":"veyra","pathFormat":"path",
                "linesStartAt1":true,"columnsStartAt1":true,"supportsVariableType":true
            }),
        )?;
        Ok(debugger)
    }

    pub fn request(&mut self, command: &str, arguments: Value) -> io::Result<u64> {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.process
            .send(json!({"seq":seq,"type":"request","command":command,"arguments":arguments}))?;
        Ok(seq)
    }

    pub fn launch(&mut self, program: &Path, cwd: &Path, args: &[String]) -> io::Result<u64> {
        self.request(
            "launch",
            json!({"program":program,"cwd":cwd,"args":args,"noDebug":false}),
        )
    }

    pub fn breakpoints(&mut self, file: &Path, lines: &[usize]) -> io::Result<u64> {
        self.request(
            "setBreakpoints",
            json!({
                "source":{"path":file},
                "breakpoints":lines.iter().map(|line| json!({"line":line})).collect::<Vec<_>>(),
            }),
        )
    }

    pub fn step(&mut self, command: &str) -> io::Result<u64> {
        let thread = self
            .thread
            .ok_or_else(|| io::Error::other("the debug adapter has no stopped thread"))?;
        self.request(command, json!({"threadId":thread}))
    }

    pub fn poll(&mut self) -> io::Result<Option<Value>> {
        let message = self.process.poll()?;
        if let Some(message) = &message {
            if message["event"] == "stopped" {
                self.thread = message["body"]["threadId"].as_u64();
            }
            if message["type"] == "request" {
                let seq = self.next_seq;
                self.next_seq += 1;
                self.process.send(json!({
                    "seq":seq,"type":"response","request_seq":message["seq"],"success":false,
                    "command":message["command"],"message":"Veyra does not support this reverse request",
                }))?;
            }
        }
        Ok(message)
    }
}
