use std::{
    io,
    path::{Path, PathBuf},
    process::Command,
};

pub struct Change {
    pub status: String,
    pub path: String,
    pub previous: Option<String>,
}

fn run(root: &Path, args: &[&str]) -> io::Result<Vec<u8>> {
    let output = Command::new("git")
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .args(["--no-pager", "-c", "core.fsmonitor=false"])
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(output.stdout)
}

pub fn root(path: &Path) -> io::Result<PathBuf> {
    let bytes = run(path, &["rev-parse", "--show-toplevel"])?;
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
    #[cfg(unix)]
    {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        Ok(PathBuf::from(OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    Ok(PathBuf::from(
        std::str::from_utf8(bytes).map_err(io::Error::other)?,
    ))
}

pub fn status(root: &Path) -> io::Result<(String, Vec<Change>)> {
    let branch = run(root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .or_else(|_| run(root, &["symbolic-ref", "--short", "HEAD"]))?;
    let branch = String::from_utf8_lossy(&branch).trim().to_owned();
    let raw = run(
        root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=normal"],
    )?;
    let mut records = raw.split(|&b| b == 0);
    let mut changes = Vec::new();
    while let Some(record) = records.next().filter(|r| r.len() > 3) {
        let status = String::from_utf8_lossy(&record[..2]).into_owned();
        let previous = if status.contains(['R', 'C']) {
            records
                .next()
                .map(|old| String::from_utf8_lossy(old).into_owned())
        } else {
            None
        };
        changes.push(Change {
            status,
            path: String::from_utf8_lossy(&record[3..]).into_owned(),
            previous,
        });
    }
    Ok((branch, changes))
}

pub fn diff(root: &Path, path: Option<&str>, staged: bool) -> io::Result<String> {
    let mut args = vec!["diff", "--no-ext-diff", "--no-textconv", "--no-color"];
    if staged {
        args.push("--cached");
    }
    args.push("--");
    args.extend(path);
    let output = text(run(root, &args)?);
    if output.is_empty()
        && !staged
        && let Some(path) = path
    {
        let untracked = status(root)?
            .1
            .into_iter()
            .any(|entry| entry.status == "??" && entry.path == path);
        if untracked {
            let path_on_disk = root.join(path).canonicalize()?;
            if !path_on_disk.starts_with(root.canonicalize()?) {
                return Err(io::Error::other("Path resolves outside the repository"));
            }
            if std::fs::metadata(&path_on_disk)?.len() > 2 * 1024 * 1024 {
                return Err(io::Error::other("Untracked file is too large for a diff"));
            }
            let contents = std::fs::read_to_string(path_on_disk)?;
            return Ok(similar::TextDiff::from_lines("", contents.as_str())
                .unified_diff()
                .header("/dev/null", path)
                .to_string());
        }
    }
    Ok(output)
}

pub fn stage(root: &Path, path: &str, staged: bool) -> io::Result<()> {
    if staged {
        run(root, &["add", "--", path])?;
    } else {
        if run(root, &["rev-parse", "--verify", "HEAD"]).is_ok() {
            run(root, &["restore", "--staged", "--", path])?;
        } else {
            run(root, &["rm", "--cached", "--", path])?;
        }
    }
    Ok(())
}

pub fn history(root: &Path, path: Option<&str>) -> io::Result<String> {
    let mut args = vec![
        "log",
        "--max-count=100",
        "--date=short",
        "--format=%h  %ad  %an  %s",
    ];
    if path.is_some() {
        args.push("--follow");
    }
    args.push("--");
    args.extend(path);
    run(root, &args).map(text)
}

pub fn branches(root: &Path) -> io::Result<String> {
    run(
        root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--count=150",
            "--format=%(HEAD) %(refname:short)  %(objectname:short)  %(subject)",
            "refs/heads",
            "refs/remotes",
        ],
    )
    .map(text)
}

pub fn blame(root: &Path, path: &str, from: usize, to: usize) -> io::Result<String> {
    let range = format!("{from},{to}");
    run(root, &["blame", "-L", &range, "--date=short", "--", path]).map(text)
}

pub fn stashes(root: &Path) -> io::Result<String> {
    run(root, &["stash", "list", "--format=%gd  %s"]).map(text)
}

pub fn commit(root: &Path, message: &str) -> io::Result<String> {
    if message.trim().is_empty() {
        return Err(io::Error::other("Commit message is empty"));
    }
    run(root, &["commit", "-m", message]).map(text)
}

pub fn stash(root: &Path, message: &str) -> io::Result<String> {
    run(root, &["stash", "push", "-m", message]).map(text)
}

pub fn apply_stash(root: &Path, index: usize) -> io::Result<String> {
    run(root, &["stash", "apply", &format!("stash@{{{index}}}")]).map(text)
}

pub fn switch(root: &Path, branch: &str) -> io::Result<String> {
    run(root, &["check-ref-format", "--branch", branch])?;
    run(root, &["switch", "--", branch]).map(text)
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracks_stages_and_commit_history_in_a_real_repository() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        run(root, &["init", "-q"]).unwrap();
        run(root, &["config", "user.email", "test@example.invalid"]).unwrap();
        run(root, &["config", "user.name", "Xenia test"]).unwrap();
        std::fs::write(root.join("a.txt"), "A line\n").unwrap();
        assert_eq!(status(root).unwrap().1[0].status, "??");
        stage(root, "a.txt", true).unwrap();
        assert_eq!(status(root).unwrap().1[0].status, "A ");
        commit(root, "Add text").unwrap();
        let old = history(root, Some("a.txt")).unwrap();
        assert!(old.contains("Add text"));
        assert!(blame(root, "a.txt", 1, 1).unwrap().contains("A line"));
        assert!(branches(root).unwrap().contains("Add text"));
    }
}
