use serde_json::{Value, json};
use similar::TextDiff;
use std::{io, time::Duration};
use xenia_core::{Document, Edit};

pub const CONTEXT_LIMIT: usize = 96 * 1024;
const REPLY_LIMIT: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Chat,
    Plan,
    Build,
    Analyze,
}

impl Mode {
    fn instruction(self) -> &'static str {
        match self {
            Self::Chat => "Answer questions about the code. Give concise explanations.",
            Self::Plan => "Provide a step-by-step implementation plan. Do not edit files.",
            Self::Analyze => "Review the code and describe specific issues and improvements.",
            Self::Build => {
                "Return a JSON object with a string summary and a string replacement containing the complete revised active file. Do not emit commands."
            }
        }
    }
}

pub struct Context {
    pub file: String,
    pub text: String,
    pub open_files: Vec<String>,
    pub root: String,
}

pub enum Response {
    Text(String),
    Proposal {
        summary: String,
        replacement: String,
    },
}

pub fn query(
    endpoint: &str,
    model: &str,
    mode: Mode,
    prompt: &str,
    context: &Context,
) -> io::Result<Response> {
    if model.trim().is_empty() {
        return Err(io::Error::other(
            "set ai_model in the profile configuration",
        ));
    }
    let base = url::Url::parse(endpoint).map_err(io::Error::other)?;
    let local = match base.host() {
        Some(url::Host::Ipv4(addr)) => addr.is_loopback(),
        Some(url::Host::Ipv6(addr)) => addr.is_loopback(),
        Some(url::Host::Domain("localhost")) => true,
        _ => false,
    };
    if base.scheme() != "http" || !local || !base.username().is_empty() || base.password().is_some()
    {
        return Err(io::Error::other(
            "AI endpoint must be a loopback HTTP address",
        ));
    }
    let request_url = base.join("/api/chat").map_err(io::Error::other)?;
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .max_redirects(0)
        .proxy(None)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let context = json!({
        "root":context.root,"file":context.file,"text":context.text,"open_files":context.open_files,
    });
    let mut body = json!({
        "model":model, "stream":false,
        "messages":[
            {"role":"system","content":mode.instruction()},
            {"role":"user","content":format!("Project context (JSON data):\n{context}\n\nRequest:\n{prompt}")}
        ],
    });
    if mode == Mode::Build {
        body["format"] = "json".into();
    }
    let mut response = agent
        .post(request_url.as_str())
        .send_json(&body)
        .map_err(io::Error::other)?;
    let reply: Value = response
        .body_mut()
        .with_config()
        .limit(REPLY_LIMIT)
        .read_json()
        .map_err(io::Error::other)?;
    let text = reply["message"]["content"]
        .as_str()
        .ok_or_else(|| io::Error::other("model returned no text"))?;
    if mode != Mode::Build {
        return Ok(Response::Text(text.into()));
    }
    let data: Value = serde_json::from_str(text).map_err(io::Error::other)?;
    let replacement = data["replacement"]
        .as_str()
        .ok_or_else(|| io::Error::other("missing replacement text"))?;
    if replacement.len() > CONTEXT_LIMIT * 2 {
        return Err(io::Error::other("replacement is too large"));
    }
    Ok(Response::Proposal {
        summary: data["summary"]
            .as_str()
            .unwrap_or("Proposed changes")
            .into(),
        replacement: replacement.into(),
    })
}

pub struct Proposal {
    pub tab: u64,
    pub revision: u64,
    pub before: String,
    pub after: String,
    pub summary: String,
}

impl Proposal {
    pub fn diff(&self, filename: &str) -> String {
        let diff = TextDiff::configure()
            .timeout(Duration::from_millis(180))
            .diff_lines(&self.before, &self.after);
        format!(
            "{}\n\n{}",
            self.summary,
            diff.unified_diff()
                .context_radius(3)
                .header(filename, filename)
        )
    }

    pub fn edit(&self, tab: u64, doc: &Document) -> io::Result<Edit> {
        if self.tab != tab
            || self.revision != doc.revision()
            || self.before.len() != doc.rope().len()
            || self.before != doc.rope().slice(0..doc.rope().len())
        {
            return Err(io::Error::other("proposal is stale; generate it again"));
        }
        Ok(Edit {
            range: 0..self.before.len(),
            text: self.after.clone(),
        })
    }
}
