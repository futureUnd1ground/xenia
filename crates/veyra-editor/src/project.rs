use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
};

const LIMIT: usize = 100_000;

#[derive(Clone)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub folder: bool,
}

#[derive(Clone)]
pub struct TreeRow {
    pub path: PathBuf,
    pub depth: usize,
    pub folder: bool,
    pub expanded: bool,
    pub parent_last: bool,
}

#[derive(Default)]
pub struct ProjectIndex {
    pub files: Vec<PathBuf>,
    folders: HashMap<PathBuf, Vec<TreeEntry>>,
    pub truncated: bool,
    pub info: crate::project_tools::ProjectInfo,
}

impl ProjectIndex {
    pub fn read(root: &Path) -> io::Result<Self> {
        std::fs::read_dir(root)?;
        let mut index = Self {
            info: crate::project_tools::ProjectInfo::inspect(root),
            ..Default::default()
        };
        let mut walk = ignore::WalkBuilder::new(root);
        walk.hidden(false).require_git(false).follow_links(false);
        walk.filter_entry(|entry| {
            entry.depth() == 0
                || !entry.file_type().is_some_and(|ty| ty.is_dir())
                || !matches!(
                    entry.file_name().to_str(),
                    Some(".git" | "target" | "node_modules" | ".venv" | "__pycache__")
                )
        });
        for entry in walk.build().flatten().filter(|entry| entry.depth() > 0) {
            let Some(ty) = entry.file_type() else {
                continue;
            };
            if !ty.is_file() && !ty.is_dir() {
                continue;
            }
            let path = entry.into_path();
            let Some(parent) = path.parent() else {
                continue;
            };
            let folder = ty.is_dir();
            if !folder {
                index.files.push(path.clone());
            }
            index
                .folders
                .entry(parent.to_owned())
                .or_default()
                .push(TreeEntry { path, folder });
            if index.files.len() >= LIMIT {
                index.truncated = true;
                break;
            }
        }
        index.files.sort_unstable();
        for children in index.folders.values_mut() {
            children.sort_unstable_by(|a, b| {
                b.folder
                    .cmp(&a.folder)
                    .then_with(|| a.path.file_name().cmp(&b.path.file_name()))
            });
        }
        Ok(index)
    }

    pub fn visible(&self, root: &Path, expanded: &HashSet<PathBuf>) -> Vec<TreeRow> {
        let mut rows = Vec::new();
        let mut stack = Vec::new();
        self.children(root, 0, &mut stack);
        while let Some((entry, depth, parent_last)) = stack.pop() {
            let open = entry.folder && expanded.contains(&entry.path);
            rows.push(TreeRow {
                path: entry.path.clone(),
                depth,
                folder: entry.folder,
                expanded: open,
                parent_last,
            });
            if open {
                self.children(&entry.path, depth + 1, &mut stack);
            }
        }
        rows
    }

    fn children<'a>(
        &'a self,
        root: &Path,
        depth: usize,
        stack: &mut Vec<(&'a TreeEntry, usize, bool)>,
    ) {
        if let Some(items) = self.folders.get(root) {
            stack.extend(
                items
                    .iter()
                    .enumerate()
                    .rev()
                    .map(|(i, entry)| (entry, depth, i + 1 == items.len())),
            );
        }
    }
}

pub const ROOT_MARKERS: &[&str] = &[
    ".git",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "requirements.txt",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "CMakeLists.txt",
    "Makefile",
    "flake.nix",
    "Dockerfile",
    "compose.yaml",
    "compose.yml",
    "docker-compose.yml",
];

pub fn project_root(start: &Path) -> PathBuf {
    start
        .ancestors()
        .find(|ancestor| {
            ROOT_MARKERS
                .iter()
                .any(|marker| ancestor.join(marker).exists())
                || std::fs::read_dir(ancestor).ok().is_some_and(|items| {
                    items.take(512).flatten().any(|item| {
                        matches!(
                            item.path().extension().and_then(OsStr::to_str),
                            Some("sln" | "slnx" | "csproj")
                        )
                    })
                })
        })
        .unwrap_or(start)
        .to_owned()
}

pub fn project_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    Ok(ProjectIndex::read(root)?.files)
}
