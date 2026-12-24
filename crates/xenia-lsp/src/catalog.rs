use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

pub struct Server {
    pub id: &'static str,
    pub name: &'static str,
    pub languages: &'static [&'static str],
    pub candidates: &'static [&'static [&'static str]],
    pub upstream: &'static str,
    pub prerequisites: &'static str,
    pub platforms: &'static str,
}

macro_rules! server {
    ($id:literal, $name:literal, $langs:expr, $cmds:expr, $upstream:literal, $prereq:literal, $platforms:literal) => {
        Server {
            id: $id,
            name: $name,
            languages: $langs,
            candidates: $cmds,
            upstream: $upstream,
            prerequisites: $prereq,
            platforms: $platforms,
        }
    };
}

pub const SERVERS: &[Server] = &[
    server!(
        "rust-analyzer",
        "rust-analyzer",
        &["rust"],
        &[&["rust-analyzer"]],
        "https://rust-analyzer.github.io/book/installation.html",
        "Compatible Rust toolchain and rust-src",
        "Linux, macOS, Windows"
    ),
    server!(
        "clangd",
        "clangd",
        &["c", "cpp"],
        &[&["clangd"]],
        "https://clangd.llvm.org/installation.html",
        "Compilation database or compile flags for project configuration",
        "Linux, macOS, Windows"
    ),
    server!(
        "pyright",
        "Pyright / BasedPyright",
        &["python"],
        &[
            &["basedpyright-langserver", "--stdio"],
            &["pyright-langserver", "--stdio"]
        ],
        "https://docs.basedpyright.com/latest/installation/command-line-and-language-server/",
        "Node.js for npm or a supported Python interpreter for BasedPyright",
        "Linux, macOS, Windows"
    ),
    server!(
        "typescript-language-server",
        "TypeScript Language Server",
        &[
            "typescript",
            "typescriptreact",
            "javascript",
            "javascriptreact"
        ],
        &[&["typescript-language-server", "--stdio"]],
        "https://github.com/typescript-language-server/typescript-language-server",
        "Node.js and TypeScript",
        "Linux, macOS, Windows"
    ),
    server!(
        "gopls",
        "gopls",
        &["go"],
        &[&["gopls"]],
        "https://go.dev/gopls/",
        "Supported Go toolchain",
        "Linux, macOS, Windows"
    ),
    server!(
        "lua-language-server",
        "Lua Language Server",
        &["lua"],
        &[&["lua-language-server"]],
        "https://luals.github.io/wiki/usage/",
        "Complete LuaLS distribution",
        "Linux, macOS, Windows"
    ),
    server!(
        "jdtls",
        "Eclipse JDT LS",
        &["java"],
        &[&["jdtls"]],
        "https://github.com/eclipse-jdtls/eclipse.jdt.ls",
        "JDK required by the chosen JDT LS release",
        "Linux, macOS, Windows with upstream launcher"
    ),
    server!(
        "roslyn",
        "Roslyn Language Server",
        &["csharp"],
        &[&["roslyn-language-server"]],
        "https://github.com/dotnet/roslyn/tree/main/src/LanguageServer/roslyn-language-server",
        "Compatible .NET runtime and C# project SDK",
        "Linux, macOS, Windows"
    ),
    server!(
        "zls",
        "ZLS",
        &["zig"],
        &[&["zls"]],
        "https://github.com/zigtools/zls",
        "Matching Zig version",
        "Linux, macOS, Windows"
    ),
    server!(
        "nil",
        "nil / nixd",
        &["nix"],
        &[&["nil"], &["nixd"]],
        "https://github.com/oxalica/nil",
        "Nix environment for flake resolution",
        "Linux, macOS"
    ),
    server!(
        "bash-language-server",
        "Bash Language Server",
        &["shellscript"],
        &[&["bash-language-server", "start"]],
        "https://github.com/bash-lsp/bash-language-server",
        "Node.js and Bash, optional ShellCheck",
        "Linux, macOS, Windows with suitable Bash environment"
    ),
    server!(
        "phpactor",
        "PHPactor",
        &["php"],
        &[&["phpactor", "language-server"]],
        "https://phpactor.readthedocs.io/en/master/usage/standalone.html",
        "PHP required by the selected PHAR release",
        "Linux, macOS, Windows with explicit PHP launcher"
    ),
    server!(
        "ruby-lsp",
        "Ruby LSP",
        &["ruby"],
        &[&["ruby-lsp"]],
        "https://shopify.github.io/ruby-lsp/",
        "Supported Ruby and Bundler",
        "Linux, macOS, Windows with Ruby environment"
    ),
    server!(
        "yaml-language-server",
        "YAML Language Server",
        &["yaml"],
        &[&["yaml-language-server", "--stdio"]],
        "https://github.com/redhat-developer/yaml-language-server",
        "Node.js",
        "Linux, macOS, Windows"
    ),
];

pub fn server_for(language: &str) -> Option<&'static Server> {
    SERVERS
        .iter()
        .find(|server| server.languages.contains(&language))
}

pub fn discover(language: &str) -> Option<Vec<String>> {
    let server = server_for(language)?;
    if cfg!(windows) && server.id == "nil" {
        return None;
    }
    server.candidates.iter().find_map(|arguments| {
        let (program, args) = arguments.split_first()?;
        let located = find_program(program)?;
        Some(
            std::iter::once(located.to_string_lossy().into_owned())
                .chain(args.iter().map(|arg| (*arg).into()))
                .collect(),
        )
    })
}

pub fn find_program(program: &str) -> Option<PathBuf> {
    let program = Path::new(program);
    if program.is_absolute() {
        return executable(program).then(|| program.to_owned());
    }
    if program.components().count() != 1 {
        return None;
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            let path = dir.join(program);
            if executable(&path) {
                return Some(path);
            }
            if cfg!(windows) && path.extension().is_none() {
                return [OsStr::new("exe"), OsStr::new("cmd"), OsStr::new("bat")]
                    .into_iter()
                    .map(|ext| path.with_extension(ext))
                    .find(|file| executable(file));
            }
            None
        })
}

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        matches!(
            path.extension()
                .and_then(OsStr::to_str)
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("exe" | "cmd" | "bat" | "com")
        )
    }
}
