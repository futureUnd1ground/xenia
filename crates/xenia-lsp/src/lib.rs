pub mod catalog;
pub mod install;
pub mod languages;
pub mod protocol;
pub mod syntax;

use protocol::Process;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    path::Path,
    time::{Duration, Instant},
};
use xenia_core::{Change, Edit, Rope};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl Position {
    pub fn from_offset(rope: &Rope, offset: usize) -> Self {
        let line = rope.line_of(offset);
        let start = rope.line_start(line);
        Self {
            line,
            character: rope.slice(start..offset).encode_utf16().count(),
        }
    }

    pub fn offset(self, rope: &Rope) -> Option<usize> {
        if self.line >= rope.lines() {
            return None;
        }
        let range = rope.line_range(self.line);
        let mut start = range.start;
        let mut units = 0;
        while start < range.end {
            if units == self.character {
                return Some(start);
            }
            let (chunk, base) = rope.chunk_at(start);
            let stop = range.end.min(base + chunk.len());
            for ch in chunk[start - base..stop - base].chars() {
                if units >= self.character {
                    return (units == self.character).then_some(start);
                }
                units += ch.len_utf16();
                start += ch.len_utf8();
            }
        }
        (units == self.character).then_some(start)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextEdit {
    pub range: Range,
    pub new_text: String,
}

impl TextEdit {
    pub fn into_edit(self, rope: &Rope) -> Option<Edit> {
        Some(Edit {
            range: self.range.start.offset(rope)?..self.range.end.offset(rope)?,
            text: self.new_text,
        })
    }
}

pub fn uri(path: &Path) -> io::Result<String> {
    url::Url::from_file_path(path)
        .map(String::from)
        .map_err(|_| io::Error::other("expected an absolute file path"))
}

pub fn path(uri: &str) -> Option<std::path::PathBuf> {
    url::Url::parse(uri).ok()?.to_file_path().ok()
}

pub fn language(path: &Path) -> &'static str {
    languages::detect(Some(path), None).id
}

pub struct Client {
    process: Process,
    next_id: u64,
    initialize: u64,
    ready: bool,
    sync: u64,
    save: Option<bool>,
    pending: Vec<Value>,
    documents: HashMap<String, (u64, Rope)>,
    launched: Instant,
}

impl Client {
    pub fn launch(command: &[String], root: &Path) -> io::Result<Self> {
        let process = Process::spawn(command, Some(root))?;
        let root_uri = uri(root)?;
        process.send(json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "processId": std::process::id(), "rootUri": root_uri,
                "clientInfo": {"name": "Xenia", "version": env!("CARGO_PKG_VERSION")},
                "workspaceFolders": [{"uri": root_uri, "name": root.file_name().unwrap_or_default().to_string_lossy()}],
                "capabilities": {
                    "general": {"positionEncodings":["utf-16"]},
                    "workspace": {"workspaceFolders":true, "configuration":true, "workspaceEdit":{"documentChanges":true}},
                    "textDocument": {"publishDiagnostics":{"versionSupport":true}}
                }
            }
        }))?;
        Ok(Self {
            process,
            next_id: 2,
            initialize: 1,
            ready: false,
            sync: 1,
            save: None,
            pending: vec![],
            documents: HashMap::new(),
            launched: Instant::now(),
        })
    }

    fn send(&mut self, value: Value) -> io::Result<()> {
        if self.ready {
            self.process.send(value)
        } else if self.pending.len() < 64 {
            self.pending.push(value);
            Ok(())
        } else {
            Err(io::Error::other(
                "language server initialization queue is full",
            ))
        }
    }

    pub fn notify(&mut self, method: &str, params: Value) -> io::Result<()> {
        self.send(json!({"jsonrpc":"2.0","method":method,"params":params}))
    }

    pub fn request(&mut self, method: &str, params: Value) -> io::Result<u64> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        Ok(id)
    }

    pub fn sync(
        &mut self,
        uri: &str,
        language: &str,
        version: u64,
        text: &Rope,
        change: Option<Change>,
    ) -> io::Result<()> {
        match self.documents.get(uri) {
            None => self.notify("textDocument/didOpen", json!({
                "textDocument":{"uri":uri,"languageId":language,"version":version,"text":text.slice(0..text.len())}
            }))?,
            Some((old, _)) if *old == version => return Ok(()),
            Some((_, _)) if self.ready && self.sync == 0 => {}
            Some((old_version, old)) => {
                let mut message = json!({
                    "jsonrpc":"2.0", "method":"textDocument/didChange",
                    "params":{"textDocument":{"uri":uri,"version":version}},
                });
                if !self.ready || self.sync == 2 {
                    let change = change.filter(|_| *old_version + 1 == version)
                        .unwrap_or(Change { old: 0..old.len(), new_end: text.len() });
                    message["params"]["contentChanges"] = json!([{
                        "range":{"start":Position::from_offset(old, change.old.start),
                            "end":Position::from_offset(old, change.old.end)},
                        "text":text.slice(change.old.start..change.new_end),
                    }]);
                }
                if !self.ready {
                    message["xeniaFullText"] = text.slice(0..text.len()).into();
                } else if self.sync == 1 {
                    message["params"]["contentChanges"] = json!([{"text":text.slice(0..text.len())}]);
                }
                self.send(message)?;
            }
        }
        self.documents.insert(uri.into(), (version, text.clone()));
        Ok(())
    }

    pub fn close(&mut self, uri: &str) -> io::Result<()> {
        if self.documents.remove(uri).is_some() {
            self.notify("textDocument/didClose", json!({"textDocument":{"uri":uri}}))?;
        }
        Ok(())
    }

    pub fn log_line(&self) -> Option<String> {
        self.process.log_line()
    }

    pub fn save(&mut self, uri: &str) -> io::Result<()> {
        if let Some(include_text) = self.save {
            let mut params = json!({"textDocument":{"uri":uri}});
            if include_text && let Some((_, rope)) = self.documents.get(uri) {
                params["text"] = rope.slice(0..rope.len()).into();
            }
            self.notify("textDocument/didSave", params)?;
        }
        Ok(())
    }

    pub fn poll(&mut self) -> io::Result<Option<Value>> {
        if !self.ready && self.launched.elapsed() > Duration::from_secs(30) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "language server initialization timed out",
            ));
        }
        loop {
            let Some(message) = self.process.poll()? else {
                return Ok(None);
            };
            if message["id"].as_u64() == Some(self.initialize) && !self.ready {
                if let Some(error) = message.get("error") {
                    return Err(io::Error::other(error.to_string()));
                }
                let caps = &message["result"]["capabilities"];
                if caps["positionEncoding"]
                    .as_str()
                    .is_some_and(|encoding| encoding != "utf-16")
                {
                    return Err(io::Error::other(
                        "server chose an unsupported position encoding",
                    ));
                }
                self.sync = caps["textDocumentSync"]
                    .as_u64()
                    .or_else(|| caps["textDocumentSync"]["change"].as_u64())
                    .unwrap_or(1);
                self.save = match &caps["textDocumentSync"]["save"] {
                    Value::Bool(true) => Some(false),
                    Value::Object(options) => Some(
                        options
                            .get("includeText")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    ),
                    _ => None,
                };
                self.ready = true;
                self.notify("initialized", json!({}))?;
                for mut value in std::mem::take(&mut self.pending) {
                    if value["method"] == "textDocument/didChange" {
                        if self.sync == 0 {
                            continue;
                        }
                        let full = value
                            .as_object_mut()
                            .and_then(|message| message.remove("xeniaFullText"));
                        if self.sync == 1 {
                            value["params"]["contentChanges"] = json!([{"text":full}]);
                        }
                    }
                    self.process.send(value)?;
                }
                return Ok(Some(
                    json!({"method":"xenia/ready","version":message["result"]["serverInfo"]["version"]}),
                ));
            }
            if let (Some(method), Some(id)) = (message["method"].as_str(), message.get("id")) {
                let response = match method {
                    "workspace/configuration" => {
                        let count = message["params"]["items"].as_array().map_or(0, Vec::len);
                        json!({"jsonrpc":"2.0","id":id,"result":vec![Value::Null; count]})
                    }
                    "workspace/workspaceFolders"
                    | "window/workDoneProgress/create"
                    | "client/registerCapability" => {
                        json!({"jsonrpc":"2.0","id":id,"result":null})
                    }
                    _ => {
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unsupported by Xenia"}})
                    }
                };
                self.process.send(response)?;
                continue;
            }
            return Ok(Some(message));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf16_positions_reject_half_surrogates() {
        let rope = Rope::from("a🦀ѣ\r\nnew");
        let p = Position::from_offset(&rope, 5);
        assert_eq!((p.line, p.character), (0, 3));
        assert_eq!(p.offset(&rope), Some(5));
        assert_eq!(
            Position {
                line: 0,
                character: 2
            }
            .offset(&rope),
            None
        );
        assert_eq!(
            Position {
                line: 0,
                character: 5
            }
            .offset(&rope),
            None
        );
    }
}
