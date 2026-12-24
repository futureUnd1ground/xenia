use super::*;

pub struct Session {
    pub documents: Vec<Document>,
    pub active: usize,
    pub root: Option<PathBuf>,
    pub layout: SessionLayout,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionLayout {
    pub views: Vec<SessionView>,
    pub pane: usize,
    pub sidebar: Option<bool>,
    pub focus: bool,
    pub workspace: WorkspaceLayout,
    pub pinned: Vec<usize>,
    pub groups: Vec<Vec<usize>>,
    pub recent_roots: Vec<PathBuf>,
    pub languages: Vec<(usize, String)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SplitAxis {
    #[default]
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SidePanel {
    #[default]
    #[serde(alias = "assistant")]
    Project,
    Git,
    Extensions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DockPanel {
    Terminal,
    Problems,
    Output,
    Debug,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceLayout {
    pub split: SplitAxis,
    pub split_ratio: f32,
    pub side: SidePanel,
    pub side_right: bool,
    pub side_width: Option<u16>,
    pub outline: bool,
    pub outline_width: u16,
    pub dock: Option<DockPanel>,
    pub dock_height: Option<u16>,
}

impl Default for WorkspaceLayout {
    fn default() -> Self {
        Self {
            split: SplitAxis::Vertical,
            split_ratio: 0.5,
            side: SidePanel::Project,
            side_right: false,
            side_width: None,
            outline: true,
            outline_width: 216,
            dock: None,
            dock_height: None,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SessionView {
    pub tab: usize,
    pub top: usize,
    pub left: usize,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    active: usize,
    root: Option<PathBuf>,
    tabs: Vec<Tab>,
    #[serde(default)]
    layout: SessionLayout,
}

#[derive(Serialize, Deserialize)]
struct Tab {
    title: String,
    path: Option<PathBuf>,
    snapshot: Option<String>,
    selections: Vec<Selection>,
    base_len: Option<u64>,
    base_modified: Option<SystemTime>,
    #[serde(default)]
    modified: Option<bool>,
}

pub struct SessionSnapshot {
    manifest: Manifest,
    buffers: Vec<Option<Rope>>,
}

impl SessionSnapshot {
    pub fn capture<'a>(
        documents: impl IntoIterator<Item = &'a Document>,
        active: usize,
        root: Option<PathBuf>,
        layout: SessionLayout,
    ) -> Self {
        let documents: Vec<_> = documents.into_iter().collect();
        let tabs = documents
            .iter()
            .map(|doc| Tab {
                title: doc.title().into(),
                path: doc.path.clone(),
                snapshot: None,
                selections: doc.selections().to_vec(),
                base_len: doc.disk.as_ref().map(|s| s.len),
                base_modified: doc.disk.as_ref().and_then(|s| s.modified),
                modified: Some(doc.dirty()),
            })
            .collect();
        let buffers = documents
            .iter()
            .map(|doc| (doc.dirty() || doc.path.is_none()).then(|| doc.rope().clone()))
            .collect();
        Self {
            manifest: Manifest {
                version: 1,
                active,
                root,
                tabs,
                layout,
            },
            buffers,
        }
    }
}

pub fn write_session(directory: &Path, mut snapshot: SessionSnapshot) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let path = directory.join("session.json");
    let previous = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).ok());
    let mut files = Vec::new();
    for (tab, rope) in snapshot.manifest.tabs.iter_mut().zip(snapshot.buffers) {
        if let Some(rope) = rope {
            let mut file = tempfile::Builder::new()
                .prefix("buffer-")
                .tempfile_in(directory)?;
            write_rope(&rope, file.as_file_mut())?;
            tab.snapshot = file
                .path()
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned);
            files.push(file.into_temp_path());
        }
    }
    let mut manifest = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(manifest.as_file_mut(), &snapshot.manifest)?;
    manifest.as_file().sync_all()?;
    for file in files {
        file.keep()?;
    }
    manifest.persist(path)?;
    if let Some(previous) = previous.filter(|m| m.version == 1) {
        for name in previous
            .tabs
            .into_iter()
            .filter_map(|tab| tab.snapshot)
            .filter(|s| is_snapshot_name(s))
        {
            let _ = fs::remove_file(directory.join(name));
        }
    }
    Ok(())
}

fn is_snapshot_name(name: &str) -> bool {
    name.starts_with("buffer-") && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn read_session(directory: &Path) -> io::Result<Session> {
    let manifest: Manifest = serde_json::from_reader(File::open(directory.join("session.json"))?)?;
    if manifest.version != 1 {
        return Err(invalid("unsupported session version"));
    }
    let mut documents = Vec::with_capacity(manifest.tabs.len());
    for tab in manifest.tabs {
        let mut doc = match (tab.snapshot, tab.path) {
            (Some(name), path) if is_snapshot_name(&name) => {
                let rope = Rope::from_reader(File::open(directory.join(name))?)?;
                let disk = tab.base_len.map(|len| Stamp {
                    len,
                    modified: tab.base_modified,
                });
                let mut doc = Document::new(rope, tab.title, path, disk);
                if tab.modified.unwrap_or(true) {
                    doc.saved = None;
                }
                doc
            }
            (Some(_), _) => return Err(invalid("invalid recovery filename")),
            (None, Some(path)) => Document::open(&path)?,
            (None, None) => Document::scratch(tab.title, ""),
        };
        doc.set_selections(tab.selections);
        documents.push(doc);
    }
    Ok(Session {
        documents,
        active: manifest.active,
        root: manifest.root,
        layout: manifest.layout,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_restores_unsaved_content_and_split_layout() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("code.txt");
        fs::write(&file, "before\n").unwrap();
        let mut doc = Document::open(&file).unwrap();
        doc.edit_selections("unsaved ", false, false).unwrap();
        let directory = temp.path().join("recovery");
        let layout = SessionLayout {
            views: vec![
                SessionView {
                    tab: 0,
                    top: 0,
                    left: 0,
                },
                SessionView {
                    tab: 0,
                    top: 1,
                    left: 0,
                },
            ],
            pane: 1,
            sidebar: Some(false),
            focus: false,
            ..Default::default()
        };
        write_session(
            &directory,
            SessionSnapshot::capture([&doc], 0, Some(temp.path().into()), layout),
        )
        .unwrap();
        let restored = read_session(&directory).unwrap();
        let doc = &restored.documents[0];
        assert_eq!(doc.rope().slice(0..doc.rope().len()), "unsaved before\n");
        assert!(doc.dirty());
        assert_eq!(restored.layout.views.len(), 2);
        assert_eq!(restored.layout.pane, 1);
        assert_eq!(fs::read_to_string(&file).unwrap(), "before\n");
    }
}
