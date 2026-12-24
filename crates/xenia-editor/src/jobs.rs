use crate::project::{ProjectIndex, project_root};
use std::fs::File;
use std::{io, path::PathBuf, sync::mpsc, thread};
use xenia_config::{Config, Profile};
use xenia_core::{
    DiskState, DiskWatch, Document, Rope, Save, Saved, Session, SessionSnapshot, read_session,
    write_session,
};

pub enum Job {
    Open(PathBuf, u64),
    Markdown(String, Rope),
    Save(u64, Save, Option<PathBuf>),
    CheckDisk(Vec<(u64, DiskWatch)>),
    Reload(PathBuf, u64, u64),
    DiskDiff(PathBuf, Rope),
    HistoryList(PathBuf, PathBuf, u64),
    HistoryDiff(PathBuf, PathBuf, u64, u64, Rope),
    Restore(PathBuf),
    Recovery(PathBuf, SessionSnapshot),
    Project(PathBuf, u64),
    ProjectFolders(PathBuf),
    Config(Profile),
    Setting(Profile, usize, Option<String>),
    ImportSettings(Profile, PathBuf),
    Bind(Profile, String, String),
    Trust(Profile, PathBuf, bool),
    DiscoverLanguage(&'static str, PathBuf),
    PinServer(Profile, PathBuf, Option<String>),
    ExportSettings(Profile, PathBuf),
    Find {
        request: u64,
        tab: u64,
        revision: u64,
        rope: Rope,
        needle: String,
        from: usize,
    },
    Barrier(mpsc::Sender<()>),
}

pub enum Event {
    Open(u64, io::Result<(Document, Option<PathBuf>)>),
    Preview(String, io::Result<crate::Preview>),
    Directory(u64, PathBuf, io::Result<ProjectIndex>),
    ProjectFolders(PathBuf, Vec<(String, String)>),
    Save(u64, io::Result<Saved>),
    Disk(Vec<(u64, DiskWatch, DiskState)>),
    Reload(u64, u64, io::Result<Document>),
    DiskDiff(io::Result<String>),
    HistoryList(u64, io::Result<Vec<(PathBuf, String)>>),
    HistoryDiff(u64, u64, io::Result<(Rope, String)>),
    Restore(io::Result<Session>),
    Recovery(io::Result<()>),
    Config(io::Result<Config>),
    Preferences(io::Result<Config>),
    SettingsExported(io::Result<()>),
    DiscoveredLanguage(&'static str, Option<Vec<String>>, Vec<(String, PathBuf)>),
    Find {
        request: u64,
        tab: u64,
        revision: u64,
        result: Option<std::ops::Range<usize>>,
    },
}

fn load_project(path: PathBuf, generation: u64) -> Event {
    match path.canonicalize() {
        Ok(root) => {
            let result = ProjectIndex::read(&root);
            Event::Directory(generation, root, result)
        }
        Err(error) => Event::Directory(generation, path, Err(error)),
    }
}

pub fn worker() -> (
    mpsc::Sender<Job>,
    mpsc::Receiver<Event>,
    thread::JoinHandle<()>,
) {
    let (send, receive) = mpsc::channel();
    let (report, events) = mpsc::channel();
    let worker = thread::spawn(move || {
        while let Ok(job) = receive.recv() {
            let event = match job {
                Job::Open(path, generation) if path.is_dir() => load_project(path, generation),
                Job::Project(path, generation) => load_project(path, generation),
                Job::ProjectFolders(path) => {
                    let entries = crate::explorer::project_folders(&path);
                    Event::ProjectFolders(path, entries)
                }
                Job::Open(path, _) if crate::preview::is_image(&path) && path.is_file() => {
                    let title = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    Event::Preview(title, crate::preview::image(&path))
                }
                Job::Markdown(title, rope) => Event::Preview(
                    title,
                    Ok(crate::Preview::Markdown(crate::preview::markdown(&rope))),
                ),
                Job::Open(path, generation) => Event::Open(
                    generation,
                    Document::open(&path).map(|doc| {
                        let root = doc
                            .path()
                            .and_then(std::path::Path::parent)
                            .map(project_root);
                        (doc, root)
                    }),
                ),
                Job::Save(id, save, history) => {
                    let (path, rope) = save.snapshot();
                    let sample =
                        history.map(|directory| (directory, path.to_owned(), rope.clone()));
                    let result = save.write();
                    if result.is_ok()
                        && let Some((directory, path, rope)) = sample
                    {
                        let _ = crate::history::record(&directory, &path, &rope);
                    }
                    Event::Save(id, result)
                }
                Job::CheckDisk(watches) => Event::Disk(
                    watches
                        .into_iter()
                        .map(|(id, watch)| {
                            let state = watch.state();
                            (id, watch, state)
                        })
                        .collect(),
                ),
                Job::Reload(path, tab, revision) => Event::Reload(
                    tab,
                    revision,
                    path.metadata().and_then(|_| Document::open(&path)),
                ),
                Job::DiskDiff(path, before) => {
                    Event::DiskDiff(Document::open(&path).and_then(|document| {
                        crate::history::difference(&path, &before, document.rope())
                    }))
                }
                Job::HistoryList(directory, path, id) => {
                    Event::HistoryList(id, crate::history::snapshots(&directory, &path))
                }
                Job::HistoryDiff(sample, path, tab, revision, before) => Event::HistoryDiff(
                    tab,
                    revision,
                    File::open(sample)
                        .and_then(Rope::from_reader)
                        .and_then(|after| {
                            crate::history::difference(&path, &before, &after)
                                .map(|diff| (after, diff))
                        }),
                ),
                Job::Restore(path) => Event::Restore(read_session(&path)),
                Job::Recovery(path, snapshot) => Event::Recovery(write_session(&path, snapshot)),
                Job::Config(profile) => Event::Config(profile.load()),
                Job::Setting(profile, index, value) => {
                    Event::Preferences(profile.replace_setting(index, value.as_deref()))
                }
                Job::ImportSettings(profile, path) => Event::Preferences(profile.import(&path)),
                Job::Bind(profile, sequence, action) => {
                    Event::Preferences(profile.bind(&sequence, &action))
                }
                Job::Trust(profile, path, trusted) => {
                    Event::Preferences(profile.set_trust(&path, trusted))
                }
                Job::DiscoverLanguage(language, registry) => {
                    let managed = if language == "rust" {
                        xenia_lsp::install::installed(&registry)
                            .into_iter()
                            .filter_map(|version| {
                                xenia_lsp::install::installed_binary(&registry, &version)
                                    .map(|path| (version, path))
                            })
                            .collect()
                    } else {
                        vec![]
                    };
                    Event::DiscoveredLanguage(
                        language,
                        xenia_lsp::catalog::discover(language),
                        managed,
                    )
                }
                Job::PinServer(profile, root, version) => {
                    Event::Preferences(profile.pin_rust_analyzer(&root, version.as_deref()))
                }
                Job::ExportSettings(profile, path) => {
                    Event::SettingsExported(profile.export(&path))
                }
                Job::Find {
                    request,
                    tab,
                    revision,
                    rope,
                    needle,
                    from,
                } => Event::Find {
                    request,
                    tab,
                    revision,
                    result: find(&rope, &needle, from),
                },
                Job::Barrier(done) => {
                    let _ = done.send(());
                    continue;
                }
            };
            let _ = report.send(event);
        }
    });
    (send, events, worker)
}

fn find(rope: &Rope, needle: &str, from: usize) -> Option<std::ops::Range<usize>> {
    let len = needle.len();
    let mut buffer = String::new();
    let mut consumed = 0;
    let mut first = None;
    for chunk in rope.chunks() {
        let start = consumed - buffer.len();
        buffer.push_str(chunk);
        for (offset, _) in buffer.match_indices(needle) {
            let offset = start + offset;
            first.get_or_insert(offset);
            if offset >= from {
                return Some(offset..offset + len);
            }
        }
        let keep = buffer.floor_char_boundary(buffer.len().saturating_sub(len.saturating_sub(1)));
        buffer.drain(..keep);
        consumed += chunk.len();
    }
    first.map(|offset| offset..offset + len)
}
