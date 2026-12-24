use std::{ffi::OsStr, path::Path};
use veyra_core::Rope;

pub struct Language {
    pub id: &'static str,
    pub name: &'static str,
    extensions: &'static [&'static str],
    files: &'static [&'static str],
    pub comment: &'static str,
    pub indent_suffix: &'static str,
}

macro_rules! language {
    ($id:literal, $label:literal, [$($ext:literal),*], [$($file:literal),*], $comment:literal, $indent:literal) => {
        Language { id: $id, name: $label, extensions: &[$($ext),*], files: &[$($file),*],
            comment: $comment, indent_suffix: $indent }
    };
}

pub const PLAIN: Language = language!("plaintext", "Plain text", ["txt"], [], "", "");

pub const LANGUAGES: &[Language] = &[
    language!("rust", "Rust", ["rs"], [], "//", "{"),
    language!("c", "C", ["c", "h"], [], "//", "{"),
    language!(
        "cpp",
        "C++",
        ["cpp", "c++", "cc", "cxx", "hpp", "hxx", "hh", "ixx"],
        [],
        "//",
        "{"
    ),
    language!(
        "python",
        "Python",
        ["py", "pyi", "pyw"],
        ["sconstruct", "sconscript"],
        "#",
        ":"
    ),
    language!(
        "javascript",
        "JavaScript",
        ["js", "mjs", "cjs"],
        [],
        "//",
        "{"
    ),
    language!(
        "typescript",
        "TypeScript",
        ["ts", "mts", "cts"],
        [],
        "//",
        "{"
    ),
    language!("javascriptreact", "JSX", ["jsx"], [], "//", "{"),
    language!("typescriptreact", "TSX", ["tsx"], [], "//", "{"),
    language!("html", "HTML", ["html", "htm"], [], "", ""),
    language!("css", "CSS", ["css"], [], "", "{"),
    language!("scss", "SCSS", ["scss"], [], "//", "{"),
    language!("go", "Go", ["go"], [], "//", "{"),
    language!("java", "Java", ["java"], [], "//", "{"),
    language!("kotlin", "Kotlin", ["kt", "kts"], [], "//", "{"),
    language!("csharp", "C#", ["cs", "csx"], [], "//", "{"),
    language!("lua", "Lua", ["lua"], [], "--", ""),
    language!(
        "ruby",
        "Ruby",
        ["rb", "rake", "gemspec"],
        ["gemfile", "rakefile", "guardfile", "podfile"],
        "#",
        ""
    ),
    language!("php", "PHP", ["php", "php8", "phtml"], [], "//", "{"),
    language!("swift", "Swift", ["swift"], [], "//", "{"),
    language!("dart", "Dart", ["dart"], [], "//", "{"),
    language!("zig", "Zig", ["zig", "zon"], [], "//", "{"),
    language!("nix", "Nix", ["nix"], [], "#", "{"),
    language!(
        "shellscript",
        "Bash",
        ["sh", "bash", "zsh", "bats"],
        [".bashrc", ".bash_profile", ".zshrc", ".profile"],
        "#",
        ""
    ),
    language!(
        "powershell",
        "PowerShell",
        ["ps1", "psm1", "psd1"],
        [],
        "#",
        "{"
    ),
    language!("sql", "SQL", ["sql"], [], "--", ""),
    language!("json", "JSON", ["json", "geojson"], [], "", "{"),
    language!(
        "jsonc",
        "JSONC",
        ["jsonc", "json5"],
        ["tsconfig.json", "jsconfig.json"],
        "//",
        "{"
    ),
    language!(
        "yaml",
        "YAML",
        ["yaml", "yml"],
        [".clangd", ".clang-format"],
        "#",
        ":"
    ),
    language!("toml", "TOML", ["toml"], ["cargo.lock"], "#", ""),
    language!(
        "xml",
        "XML",
        [
            "xml", "xsd", "svg", "xaml", "plist", "csproj", "fsproj", "props", "targets"
        ],
        [],
        "",
        ""
    ),
    language!(
        "markdown",
        "Markdown",
        ["md", "markdown", "mdown"],
        ["readme"],
        "",
        ""
    ),
    language!(
        "dockerfile",
        "Dockerfile",
        ["dockerfile", "containerfile"],
        ["dockerfile", "containerfile"],
        "#",
        ""
    ),
    language!("cmake", "CMake", ["cmake"], ["cmakelists.txt"], "#", ""),
];

pub fn by_id(id: &str) -> Option<&'static Language> {
    if id == PLAIN.id {
        Some(&PLAIN)
    } else {
        LANGUAGES.iter().find(|language| language.id == id)
    }
}

pub fn detect(path: Option<&Path>, source: Option<&Rope>) -> &'static Language {
    if let Some(path) = path {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if name.starts_with("dockerfile.") || name.starts_with("containerfile.") {
            return by_id("dockerfile").unwrap();
        }
        if let Some(language) = LANGUAGES
            .iter()
            .find(|item| item.files.contains(&name.as_str()))
        {
            return language;
        }
        if let Some(ext) = path.extension().and_then(OsStr::to_str) {
            let ext = ext.to_ascii_lowercase();
            if let Some(language) = LANGUAGES
                .iter()
                .find(|item| item.extensions.contains(&ext.as_str()))
            {
                return language;
            }
        }
    }
    source
        .and_then(|source| {
            let rope_end = source.boundary_before_or_at(320);
            let first = source.slice(0..rope_end);
            shebang(first.lines().next().unwrap_or(""))
        })
        .unwrap_or(&PLAIN)
}

fn shebang(line: &str) -> Option<&'static Language> {
    let line = line.trim_start_matches('\u{feff}').strip_prefix("#!")?;
    let mut args = line.split_ascii_whitespace();
    let first = args.next()?.rsplit('/').next()?;
    let executable = if first == "env" {
        args.find(|item| !item.starts_with('-') && !item.contains('='))?
            .rsplit('/')
            .next()?
    } else {
        first
    };
    let id = match executable {
        word if word.starts_with("python") || word.starts_with("pypy") => "python",
        "sh" | "bash" | "zsh" | "dash" | "ksh" => "shellscript",
        "pwsh" | "powershell" => "powershell",
        "node" | "nodejs" | "bun" | "deno" => "javascript",
        "ruby" | "jruby" => "ruby",
        "lua" | "luajit" | "lua5.4" => "lua",
        "php" => "php",
        "swift" => "swift",
        "dart" => "dart",
        _ => return None,
    };
    by_id(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_names_then_extensions_then_shebang() {
        let script = Rope::from("#!/usr/bin/env -S PYTHONDONTWRITEBYTECODE=1 python3 -u\n");
        assert_eq!(
            detect(Some(Path::new("tools/check")), Some(&script)).id,
            "python"
        );
        assert_eq!(
            detect(Some(Path::new("CMakeLists.txt")), Some(&script)).id,
            "cmake"
        );
        assert_eq!(
            detect(Some(Path::new("src/upper.TSX")), Some(&script)).id,
            "typescriptreact"
        );
        assert_eq!(
            detect(Some(Path::new("Dockerfile.dev")), None).id,
            "dockerfile"
        );
        assert_eq!(detect(Some(Path::new("tsconfig.json")), None).id, "jsonc");
    }
}
