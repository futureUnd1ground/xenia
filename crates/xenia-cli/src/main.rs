use std::{
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
    time::Instant,
};
use xenia_config::Profile;
use xenia_core::{Document, Edit, Rope};
use xenia_editor::Editor;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xenia: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let launch = Instant::now();
    let mut args = std::env::args_os().skip(1);
    let mut paths = Vec::new();
    let mut profile = "default".to_owned();
    let mut restore = true;
    let mut tui = false;
    let mut measure = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--version") => {
                println!("Xenia {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--help" | "-h") => {
                println!(
                    "Xenia — code editor\n\nxenia [--tui] [--profile NAME] [--no-restore] [PATH …]\nxenia --headless [cat | info | replace START END TEXT] FILE\nxenia --measure-ui REPORT FILE\nxenia --measure-input REPORT FILE\nxenia [--profile NAME] extension list|install|update|enable|disable|grant|remove|run …\nxenia project info|files [PATH]\nxenia profile path\nxenia [--profile NAME] lsp list|install|remove|pin …"
                );
                return Ok(());
            }
            Some("--headless") => return headless(args.map(PathBuf::from).collect()),
            Some("lsp") => return lsp(&Profile::named(&profile)?, args.collect()),
            Some("extension") => return extensions(&Profile::named(&profile)?, args.collect()),
            Some("project") => return project(args.map(PathBuf::from).collect()),
            Some("profile") => {
                if args.next().is_some_and(|s| s == "path") && args.next().is_none() {
                    println!("{}", Profile::named(&profile)?.directory.display());
                    return Ok(());
                }
                return Err(io::Error::other("expected profile path"));
            }
            Some("--tui") => tui = true,
            Some("--no-restore") => restore = false,
            Some("--profile") => {
                profile = args
                    .next()
                    .and_then(|s| s.into_string().ok())
                    .ok_or_else(|| io::Error::other("expected profile name"))?
            }
            Some("--measure-ui" | "--measure-input") => {
                measure = Some((
                    args.next()
                        .map(PathBuf::from)
                        .ok_or_else(|| io::Error::other("expected report path"))?,
                    arg == "--measure-input",
                ))
            }
            Some("--") => {
                paths.extend(args.map(PathBuf::from));
                break;
            }
            Some(value) if value.starts_with('-') => {
                return Err(io::Error::other(format!("unknown option {value}")));
            }
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    if measure.is_some() && (paths.len() != 1 || tui || !paths[0].is_file()) {
        return Err(io::Error::other(
            "--measure-ui requires the GUI and one existing file",
        ));
    }
    let mut editor = Editor::new(
        Profile::named(&profile)?,
        paths,
        restore && measure.is_none(),
    );
    if measure.is_some() {
        editor.disable_recovery();
        editor.command("standard");
    }
    if tui {
        return xenia_tui::run(editor);
    }
    #[cfg(feature = "gui")]
    return xenia_gui::run(
        editor,
        measure.map(|(path, keyboard)| xenia_gui::MeasurementOptions {
            path,
            launch,
            keyboard,
        }),
    );
    #[cfg(not(feature = "gui"))]
    {
        let _ = launch;
        Err(io::Error::other("this build provides --tui and --headless"))
    }
}

fn headless(args: Vec<PathBuf>) -> io::Result<()> {
    let (mode, file) = match args.as_slice() {
        [file] => ("cat", file),
        [mode, file] if matches!(mode.to_str(), Some("cat" | "info")) => {
            (mode.to_str().unwrap(), file)
        }
        [mode, _, _, _, file] if mode.as_os_str() == "replace" => ("replace", file),
        _ => {
            return Err(io::Error::other(
                "expected --headless [cat|info|replace START END TEXT] FILE",
            ));
        }
    };
    if file.as_os_str() == "-" && mode != "replace" {
        let mut stdin = io::stdin().lock();
        let rope = Rope::from_reader(&mut stdin)?;
        return output(mode, &rope);
    }
    if mode != "replace" {
        std::fs::File::open(file)?;
    }
    let mut document = Document::open(file)?;
    if mode == "replace" {
        let number = |i: usize| {
            args[i]
                .to_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| io::Error::other("invalid byte offset"))
        };
        let text = if args[3].as_os_str() == "-" {
            let mut text = String::new();
            io::stdin().read_to_string(&mut text)?;
            text
        } else {
            args[3]
                .to_str()
                .ok_or_else(|| io::Error::other("expected UTF-8 replacement text"))?
                .into()
        };
        if document.apply(vec![Edit {
            range: number(1)?..number(2)?,
            text,
        }])? {
            document.prepare_save(None)?.write()?;
        }
        Ok(())
    } else {
        output(mode, document.rope())
    }
}

fn output(mode: &str, rope: &Rope) -> io::Result<()> {
    if mode == "info" {
        println!("{{\"bytes\":{},\"lines\":{}}}", rope.len(), rope.lines());
        Ok(())
    } else {
        rope.write_to(io::stdout().lock())
    }
}

fn extensions(profile: &Profile, args: Vec<std::ffi::OsString>) -> io::Result<()> {
    use xenia_plugin::{Grants, install, list, remove, run, update_grants};
    let root = profile.plugins_path();
    let command = args.first().and_then(|s| s.to_str()).unwrap_or("list");
    let parameter = |index: usize| {
        args.get(index)
            .and_then(|s| s.to_str())
            .ok_or_else(|| io::Error::other("expected an extension ID"))
    };
    let flags = || {
        let mut grants = Grants::default();
        for flag in args.iter().skip(2) {
            match flag.to_str() {
                Some("--read-document") => grants.read_document = true,
                Some("--propose-edit") => grants.propose_edit = true,
                _ => {
                    return Err(io::Error::other(format!(
                        "unknown permission {}",
                        flag.to_string_lossy()
                    )));
                }
            }
        }
        Ok(grants)
    };
    match command {
        "list" if args.len() <= 1 => {
            for (item, grants) in list(&root)? {
                println!(
                    "{}\t{}\t{:?}\tread={} propose={}",
                    item.id, item.version, item.runtime, grants.read_document, grants.propose_edit
                );
            }
        }
        "install" => {
            let path = args
                .get(1)
                .map(PathBuf::from)
                .ok_or_else(|| io::Error::other("expected an extension directory"))?;
            println!("{}", install(&root, &path, flags()?)?);
        }
        "update" if args.len() == 2 => {
            println!("{}", xenia_plugin::update(&root, &PathBuf::from(&args[1]))?);
        }
        "enable" | "disable" if args.len() == 2 => {
            xenia_plugin::set_enabled(&root, parameter(1)?, command == "enable")?
        }
        "grant" => update_grants(&root, parameter(1)?, flags()?)?,
        "remove" if args.len() == 2 => remove(&root, parameter(1)?)?,
        "run" if (2..=3).contains(&args.len()) => {
            let text = if let Some(path) = args.get(2) {
                let mut text = String::new();
                std::fs::File::open(PathBuf::from(path))?
                    .take(xenia_plugin::TEXT_LIMIT as u64 + 1)
                    .read_to_string(&mut text)?;
                if text.len() > xenia_plugin::TEXT_LIMIT {
                    return Err(io::Error::other("document exceeds extension context limit"));
                }
                Some(text)
            } else {
                None
            };
            let output = run(&root, parameter(1)?, text.as_deref())?;
            println!(
                "{}",
                serde_json::json!({"message":output.message,"replacement":output.replacement})
            );
        }
        _ => {
            return Err(io::Error::other(
                "expected extension list|install|update|enable|disable|grant|remove|run",
            ));
        }
    }
    Ok(())
}

fn project(args: Vec<PathBuf>) -> io::Result<()> {
    if args.len() > 2 {
        return Err(io::Error::other("expected project info|files [PATH]"));
    }
    let path = args
        .get(1)
        .cloned()
        .map(Ok)
        .unwrap_or_else(std::env::current_dir)?;
    let path = xenia_core::absolute_path(&path)?;
    match args.first().and_then(|p| p.to_str()) {
        Some("files") => {
            for file in xenia_editor::project_files(&path)? {
                println!("{}", file.strip_prefix(&path).unwrap_or(&file).display());
            }
        }
        Some("info") => println!(
            "{}",
            serde_json::json!({"directory":path,"git_root":xenia_git::root(&path).ok()})
        ),
        _ => return Err(io::Error::other("expected project info|files [PATH]")),
    }
    Ok(())
}

fn lsp(profile: &Profile, args: Vec<std::ffi::OsString>) -> io::Result<()> {
    use xenia_lsp::{catalog, install};
    let root = profile.rust_analyzer_path();
    let arguments = args
        .iter()
        .map(|arg| {
            arg.to_str()
                .ok_or_else(|| io::Error::other("Expected UTF-8 server arguments"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    match arguments.as_slice() {
        [] | ["list"] => {
            for server in catalog::SERVERS {
                let command = server
                    .languages
                    .iter()
                    .find_map(|language| catalog::discover(language));
                println!(
                    "{}\t{}",
                    server.id,
                    command
                        .and_then(|items| items.into_iter().next())
                        .unwrap_or_else(|| "not on PATH".into())
                );
            }
            for version in install::installed(&root) {
                println!("rust-analyzer\t{version}\tmanaged");
            }
        }
        ["install", "rust-analyzer"] | ["install", "rust-analyzer", _] => {
            if profile.load()?.lsp_offline {
                return Err(io::Error::other("The server manager is offline"));
            }
            println!(
                "{}",
                install::install(&root, arguments.get(2).copied().unwrap_or("latest"))?
            );
        }
        ["remove", "rust-analyzer", version] => {
            if profile
                .load()?
                .rust_analyzer_versions
                .values()
                .any(|value| value == version)
            {
                return Err(io::Error::other("This version is pinned by a workspace"));
            }
            install::remove(&root, version)?;
        }
        ["pin", "rust-analyzer", version] | ["pin", "rust-analyzer", version, _] => {
            let installed = *version != "system";
            if installed && install::installed_binary(&root, version).is_none() {
                return Err(io::Error::other(
                    "Install this rust-analyzer version before selecting it",
                ));
            }
            let project = arguments
                .get(3)
                .map(PathBuf::from)
                .map(Ok)
                .unwrap_or_else(std::env::current_dir)?;
            profile.pin_rust_analyzer(&project, Some(version))?;
        }
        _ => {
            return Err(io::Error::other(
                "Expected lsp list|install rust-analyzer [VERSION]|remove rust-analyzer VERSION|pin rust-analyzer VERSION|system [PATH]",
            ));
        }
    }
    Ok(())
}
