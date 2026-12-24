use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const REPO: &str = "rust-lang/rust-analyzer";
const ARCHIVE_MAX: u64 = 128 * 1024 * 1024;
const BINARY_MAX: u64 = 256 * 1024 * 1024;
const PROGRAM: &str = if cfg!(windows) {
    "rust-analyzer.exe"
} else {
    "rust-analyzer"
};

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
    browser_download_url: String,
    size: u64,
}

pub fn tag(value: &str) -> bool {
    value.len() == 10
        && value.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn asset_name() -> io::Result<String> {
    let arch = std::env::consts::ARCH;
    if !matches!(arch, "x86_64" | "aarch64") {
        return Err(io::Error::other(
            "Managed rust-analyzer supports x86-64 and arm64",
        ));
    }
    let suffix = if cfg!(target_os = "linux") {
        "unknown-linux-gnu.gz"
    } else if cfg!(target_os = "macos") {
        "apple-darwin.gz"
    } else if cfg!(windows) {
        "pc-windows-msvc.zip"
    } else {
        return Err(io::Error::other(
            "No managed rust-analyzer package for this platform",
        ));
    };
    Ok(format!("rust-analyzer-{arch}-{suffix}"))
}

pub fn installed(root: &Path) -> Vec<String> {
    let Ok(items) = fs::read_dir(root) else {
        return vec![];
    };
    let mut result = items
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|ty| ty.is_dir()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            (tag(&name) && installed_binary(root, &name).is_some()).then_some(name)
        })
        .collect::<Vec<_>>();
    result.sort_unstable_by(|a, b| b.cmp(a));
    result
}

pub fn installed_binary(root: &Path, version: &str) -> Option<PathBuf> {
    if !tag(version) {
        return None;
    }
    let base = root.join(version);
    if !fs::symlink_metadata(&base).ok()?.file_type().is_dir() {
        return None;
    }
    let path = base.join(PROGRAM);
    fs::symlink_metadata(&path)
        .ok()?
        .file_type()
        .is_file()
        .then_some(path)
}

pub fn install(root: &Path, version: &str) -> io::Result<String> {
    if version != "latest" && !tag(version) {
        return Err(io::Error::other(
            "Expected a release date YYYY-MM-DD or latest",
        ));
    }
    let asset_name = asset_name()?;
    let route = if version == "latest" {
        "latest".into()
    } else {
        format!("tags/{version}")
    };
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(120)))
            .max_redirects(4)
            .build(),
    );
    let mut response = agent
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/{route}"
        ))
        .header("User-Agent", "Veyra")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(io::Error::other)?;
    let release: Release = response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_json()
        .map_err(io::Error::other)?;
    if !tag(&release.tag_name) || (version != "latest" && version != release.tag_name) {
        return Err(io::Error::other(
            "Release tag does not match the requested version",
        ));
    }
    if installed_binary(root, &release.tag_name).is_some() {
        return Ok(release.tag_name);
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == asset_name)
        .ok_or_else(|| io::Error::other("No verified release asset for this platform"))?;
    let expected = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|value| value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| {
            io::Error::other("The publisher did not provide a SHA-256 release digest")
        })?;
    let url = format!(
        "https://github.com/{REPO}/releases/download/{}/{asset_name}",
        release.tag_name
    );
    if url != asset.browser_download_url || asset.size == 0 || asset.size > ARCHIVE_MAX {
        return Err(io::Error::other(
            "Unexpected URL or size for the release asset",
        ));
    }

    fs::create_dir_all(root)?;
    let mut archive = tempfile::tempfile_in(root)?;
    let response = agent
        .get(&url)
        .header("User-Agent", "Veyra")
        .call()
        .map_err(io::Error::other)?;
    verified_copy(
        response.into_body().into_reader(),
        &mut archive,
        expected,
        asset.size,
    )?;
    let staging = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(root)?;
    let executable = staging.path().join(PROGRAM);
    let mut target = File::create(&executable)?;
    use std::io::Seek;
    archive.rewind()?;
    if asset_name.ends_with(".gz") {
        unpack(GzDecoder::new(archive), &mut target)?;
    } else {
        let mut zip = zip::ZipArchive::new(archive).map_err(io::Error::other)?;
        let binary = zip.by_name(PROGRAM).map_err(io::Error::other)?;
        if binary.is_symlink() || !binary.is_file() {
            return Err(io::Error::other(
                "Expected a regular executable in the archive",
            ));
        }
        unpack(binary, &mut target)?;
    }
    target.sync_all()?;
    drop(target);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))?;
    }
    let final_path = root.join(&release.tag_name);
    if final_path.exists() {
        return Err(io::Error::other("That server version is already present"));
    }
    fs::rename(staging.path(), final_path)?;
    Ok(release.tag_name)
}

fn verified_copy(
    mut input: impl Read,
    mut output: impl Write,
    digest: &str,
    size: u64,
) -> io::Result<()> {
    let mut hash = Sha256::new();
    let mut bytes = [0; 32_768];
    let mut count = 0u64;
    loop {
        let read = input.read(&mut bytes)?;
        if read == 0 {
            break;
        }
        count += read as u64;
        if count > size {
            return Err(io::Error::other(
                "The release asset exceeds its published size",
            ));
        }
        hash.update(&bytes[..read]);
        output.write_all(&bytes[..read])?;
    }
    if count != size || !digest_text(&hash.finalize()).eq_ignore_ascii_case(digest) {
        return Err(io::Error::other(
            "Release asset failed its size or SHA-256 check",
        ));
    }
    Ok(())
}

fn digest_text(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(result, "{byte:02x}");
    }
    result
}

fn unpack(input: impl Read, output: &mut File) -> io::Result<()> {
    let size = io::copy(&mut input.take(BINARY_MAX + 1), output)?;
    if size == 0 || size > BINARY_MAX {
        return Err(io::Error::other(
            "The executable size is outside the permitted range",
        ));
    }
    Ok(())
}

pub fn remove(root: &Path, version: &str) -> io::Result<()> {
    let path = installed_binary(root, version)
        .ok_or_else(|| io::Error::other("This rust-analyzer version is not installed"))?;
    fs::remove_file(path)?;
    fs::remove_dir(root.join(version))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_bad_digest_and_size() {
        let expected = digest_text(&Sha256::digest(b"release data"));
        let mut bytes = Vec::new();
        verified_copy(b"release data".as_slice(), &mut bytes, &expected, 12).unwrap();
        assert_eq!(bytes, b"release data");
        assert!(verified_copy(b"release DATA".as_slice(), io::sink(), &expected, 12).is_err());
        assert!(verified_copy(b"release data!".as_slice(), io::sink(), &expected, 12).is_err());
        assert!(!tag("../veyraxx"));
    }
}
