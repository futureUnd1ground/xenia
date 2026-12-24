use mlua::{ChunkMode, HookTriggers, Lua, LuaOptions, StdLib, Table, Value, VmState};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use wasmi::{
    Caller, Config, Engine, Extern, Linker, Module, Store, StoreLimits, StoreLimitsBuilder,
};

pub const TEXT_LIMIT: usize = 96 * 1024;
const MODULE_LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Runtime {
    Lua,
    Wasm,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Languages,
    Themes,
    Formatters,
    Linters,
    Debuggers,
    Keymaps,
    #[default]
    Productivity,
    Ai,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub api: u32,
    pub runtime: Runtime,
    pub entry: String,
    #[serde(default)]
    pub category: Category,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
pub struct Grants {
    pub read_document: bool,
    pub propose_edit: bool,
}

#[derive(Default)]
pub struct Output {
    pub message: String,
    pub replacement: Option<String>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && !matches!(
            value.to_ascii_lowercase().as_str(),
            "con" | "aux" | "prn" | "nul"
        )
}

fn load_manifest(directory: &Path) -> io::Result<(Manifest, Vec<u8>)> {
    let source = read_bounded(&directory.join("extension.toml"), 16 * 1024)?;
    let manifest: Manifest =
        toml::from_str(std::str::from_utf8(&source).map_err(io::Error::other)?)
            .map_err(io::Error::other)?;
    if manifest.api != 1 || !identifier(&manifest.id) {
        return Err(invalid("invalid extension ID or API version"));
    }
    if manifest.dependencies.len() > 32
        || manifest
            .dependencies
            .keys()
            .any(|id| id == &manifest.id || !identifier(id))
    {
        return Err(invalid("invalid extension dependencies"));
    }
    let entry = Path::new(&manifest.entry);
    let valid_name = entry
        .file_stem()
        .and_then(|component| component.to_str())
        .is_some_and(identifier);
    let ext = match manifest.runtime {
        Runtime::Lua => "lua",
        Runtime::Wasm => "wasm",
    };
    if entry.components().count() != 1
        || !valid_name
        || entry.extension().and_then(|s| s.to_str()) != Some(ext)
    {
        return Err(invalid("entry must be a local .lua or .wasm file"));
    }
    Ok((manifest, source))
}

fn read_bounded(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(invalid("extension file must be regular"));
    }
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(invalid("extension file exceeds size limit"));
    }
    Ok(bytes)
}

fn lock_registry(registry: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(registry)?;
    let handle = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(registry.join(".lock"))?;
    handle.lock()?;
    Ok(handle)
}

fn stage_package(
    registry: &Path,
    source: &Path,
    manifest: &Manifest,
    raw: &[u8],
    grants: Grants,
    disabled: bool,
) -> io::Result<tempfile::TempDir> {
    let module = read_bounded(&source.join(&manifest.entry), MODULE_LIMIT)?;
    let temp = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(registry)?;
    fs::write(temp.path().join("extension.toml"), raw)?;
    fs::write(temp.path().join(&manifest.entry), module)?;
    fs::write(
        temp.path().join("grants.json"),
        serde_json::to_vec(&grants)?,
    )?;
    if disabled {
        fs::write(temp.path().join("disabled"), b"")?;
    }
    Ok(temp)
}

fn version_matches(version: &str, required: &str) -> bool {
    if version == required {
        return true;
    }
    semver::Version::parse(version)
        .ok()
        .zip(semver::VersionReq::parse(required).ok())
        .is_some_and(|(version, requirement)| requirement.matches(&version))
}

fn verify_dependencies(
    registry: &Path,
    manifest: &Manifest,
    visiting: &mut HashSet<String>,
) -> io::Result<()> {
    if !visiting.insert(manifest.id.clone()) {
        return Err(invalid("extension dependency cycle"));
    }
    if visiting.len() > 32 {
        return Err(invalid("extension dependency chain exceeds limit"));
    }
    for (id, version) in &manifest.dependencies {
        let path = installed(registry, id)
            .map_err(|_| invalid(format!("Install required extension {id} ({version})")))?;
        if path.join("disabled").exists() {
            return Err(invalid(format!("Required extension {id} is disabled")));
        }
        let (dependency, _) = load_manifest(&path)?;
        if &dependency.id != id || !version_matches(&dependency.version, version) {
            return Err(invalid(format!("Extension {id} does not meet {version}")));
        }
        verify_dependencies(registry, &dependency, visiting)?;
    }
    visiting.remove(&manifest.id);
    Ok(())
}

pub fn install(registry: &Path, source: &Path, grants: Grants) -> io::Result<String> {
    let _lock = lock_registry(registry)?;
    let (manifest, raw) = load_manifest(source)?;
    let destination = registry.join(&manifest.id);
    if destination.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, manifest.id));
    }
    verify_dependencies(registry, &manifest, &mut HashSet::new())?;
    let staging = stage_package(registry, source, &manifest, &raw, grants, false)?;
    fs::rename(staging.path(), destination)?;
    Ok(manifest.id)
}

pub fn update(registry: &Path, source: &Path) -> io::Result<String> {
    let _lock = lock_registry(registry)?;
    let (manifest, raw) = load_manifest(source)?;
    let path = installed(registry, &manifest.id)?;
    verify_dependencies(registry, &manifest, &mut HashSet::new())?;
    for (item, _) in list(registry)? {
        if let Some(required) = item.dependencies.get(&manifest.id)
            && !version_matches(&manifest.version, required)
        {
            return Err(invalid(format!(
                "{} still requires version {required}",
                item.id
            )));
        }
    }
    let old_grants = grants(&path)?;
    let staging = stage_package(
        registry,
        source,
        &manifest,
        &raw,
        old_grants,
        path.join("disabled").exists(),
    )?;
    let backup = tempfile::Builder::new()
        .prefix(".previous-")
        .tempdir_in(registry)?;
    let rollback = backup.path().join("old");
    fs::rename(&path, &rollback)?;
    if let Err(error) = fs::rename(staging.path(), &path) {
        if fs::rename(&rollback, &path).is_err() {
            let location = backup.keep();
            return Err(io::Error::other(format!(
                "{error}; previous extension is at {}",
                location.display()
            )));
        }
        return Err(error);
    }
    Ok(manifest.id)
}

pub fn enabled(registry: &Path, id: &str) -> io::Result<bool> {
    Ok(!installed(registry, id)?.join("disabled").exists())
}

pub fn set_enabled(registry: &Path, id: &str, enabled: bool) -> io::Result<()> {
    let _lock = lock_registry(registry)?;
    let path = installed(registry, id)?;
    let marker = path.join("disabled");
    if enabled {
        let (manifest, _) = load_manifest(&path)?;
        verify_dependencies(registry, &manifest, &mut HashSet::new())?;
        if marker.exists() {
            fs::remove_file(marker)?;
        }
    } else {
        fs::write(marker, b"")?;
    }
    Ok(())
}

fn installed(registry: &Path, id: &str) -> io::Result<PathBuf> {
    if !identifier(id) {
        return Err(invalid("invalid extension ID"));
    }
    let path = registry.join(id);
    if !fs::symlink_metadata(&path)?.file_type().is_dir() {
        return Err(invalid("invalid installed extension directory"));
    }
    Ok(path)
}

pub fn list(registry: &Path) -> io::Result<Vec<(Manifest, Grants)>> {
    let entries = match fs::read_dir(registry) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => return Err(error),
    };
    let mut result = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let Some(id) = entry
            .file_name()
            .to_str()
            .filter(|s| identifier(s))
            .map(str::to_owned)
        else {
            continue;
        };
        let (manifest, _) = load_manifest(&entry.path())?;
        if manifest.id != id {
            return Err(invalid("extension does not match installed ID"));
        }
        result.push((manifest, grants(&entry.path())?));
    }
    result.sort_by(|(a, _), (b, _)| a.id.cmp(&b.id));
    Ok(result)
}

pub fn remove(registry: &Path, id: &str) -> io::Result<()> {
    let _lock = lock_registry(registry)?;
    if let Some((dependent, _)) = list(registry)?
        .into_iter()
        .find(|(manifest, _)| manifest.dependencies.contains_key(id))
    {
        return Err(invalid(format!(
            "{} depends on this extension",
            dependent.id
        )));
    }
    let path = installed(registry, id)?;
    let (manifest, _) = load_manifest(&path)?;
    if manifest.id != id {
        return Err(invalid("extension does not match installed ID"));
    }
    fs::remove_dir_all(path)
}

fn grants(path: &Path) -> io::Result<Grants> {
    serde_json::from_slice(&read_bounded(&path.join("grants.json"), 4096)?)
        .map_err(io::Error::other)
}

pub fn update_grants(registry: &Path, id: &str, value: Grants) -> io::Result<()> {
    let _lock = lock_registry(registry)?;
    let path = installed(registry, id)?;
    let mut temp = tempfile::NamedTempFile::new_in(&path)?;
    serde_json::to_writer(temp.as_file_mut(), &value)?;
    temp.persist(path.join("grants.json"))?;
    Ok(())
}

pub fn run(registry: &Path, id: &str, input: Option<&str>) -> io::Result<Output> {
    let path = installed(registry, id)?;
    let (manifest, _) = load_manifest(&path)?;
    if manifest.id != id {
        return Err(invalid("extension does not match installed ID"));
    }
    if path.join("disabled").exists() {
        return Err(invalid("extension is disabled"));
    }
    verify_dependencies(registry, &manifest, &mut HashSet::new())?;
    let grants = grants(&path)?;
    let input = input.filter(|_| grants.read_document).unwrap_or("");
    if input.len() > TEXT_LIMIT {
        return Err(invalid("active document is too large for this extension"));
    }
    let module = read_bounded(&path.join(manifest.entry), MODULE_LIMIT)?;
    match manifest.runtime {
        Runtime::Lua => lua(&module, input, grants),
        Runtime::Wasm if module.starts_with(b"\0asm") => wasm(&module, input, grants),
        Runtime::Wasm => Err(invalid("expected a binary WebAssembly module")),
    }
}

fn lua(source: &[u8], input: &str, grants: Grants) -> io::Result<Output> {
    let context = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )
    .map_err(io::Error::other)?;
    context
        .set_memory_limit(12 * 1024 * 1024)
        .map_err(io::Error::other)?;
    let chunks = Cell::new(1000u32);
    context
        .set_hook(
            HookTriggers::new().every_nth_instruction(2000),
            move |_, _| {
                let left = chunks.get().saturating_sub(1);
                chunks.set(left);
                if left == 0 {
                    Err(mlua::Error::RuntimeError(
                        "extension exceeded its instruction budget".into(),
                    ))
                } else {
                    Ok(VmState::Continue)
                }
            },
        )
        .map_err(io::Error::other)?;

    let safe = context.create_table().map_err(io::Error::other)?;
    for name in [
        "assert", "error", "ipairs", "next", "pairs", "select", "tonumber", "tostring", "type",
        "math", "string", "table", "utf8",
    ] {
        let value: Value = context.globals().get(name).map_err(io::Error::other)?;
        safe.set(name, value).map_err(io::Error::other)?;
    }
    safe.set("document", input).map_err(io::Error::other)?;
    let output: Table = context
        .load(source)
        .set_name("xenia-extension")
        .set_mode(ChunkMode::Text)
        .set_environment(safe)
        .eval()
        .map_err(io::Error::other)?;
    let message: Option<String> = output.raw_get("message").map_err(io::Error::other)?;
    let replacement: Option<String> = output.raw_get("replacement").map_err(io::Error::other)?;
    checked_output(message.unwrap_or_default(), replacement, grants)
}

struct State {
    limits: StoreLimits,
    input: Vec<u8>,
    grants: Grants,
    output: Output,
    write_budget: usize,
}

fn memory(caller: &Caller<'_, State>) -> Option<wasmi::Memory> {
    caller.get_export("memory").and_then(Extern::into_memory)
}

fn write_output(
    mut caller: Caller<'_, State>,
    pointer: u32,
    length: u32,
    replacement: bool,
) -> i32 {
    let size = length as usize;
    if size > caller.data().write_budget || (replacement && !caller.data().grants.propose_edit) {
        return -1;
    }
    caller.data_mut().write_budget = caller.data().write_budget.saturating_sub(size.max(1));
    let Some(memory) = memory(&caller) else {
        return -1;
    };
    let mut bytes = vec![0; size];
    if memory.read(&caller, pointer as usize, &mut bytes).is_err() {
        return -1;
    }
    let Ok(value) = String::from_utf8(bytes) else {
        return -1;
    };
    if replacement {
        caller.data_mut().output.replacement = Some(value);
    } else {
        caller.data_mut().output.message = value;
    }
    0
}

fn wasm(source: &[u8], input: &str, grants: Grants) -> io::Result<Output> {
    let engine = Engine::new(Config::default().consume_fuel(true));
    let module = Module::new(&engine, source).map_err(io::Error::other)?;
    let mut store = Store::new(
        &engine,
        State {
            limits: StoreLimitsBuilder::new()
                .memory_size(16 * 1024 * 1024)
                .tables(2)
                .table_elements(4096)
                .memories(1)
                .instances(1)
                .build(),
            input: input.as_bytes().to_vec(),
            grants,
            output: Output::default(),
            write_budget: TEXT_LIMIT * 2,
        },
    );
    store.limiter(|state| &mut state.limits);
    store.set_fuel(2_000_000).map_err(io::Error::other)?;
    let mut linker = Linker::new(&engine);
    for namespace in ["xenia", "veyra"] {
        linker
            .func_wrap(namespace, "input_len", |caller: Caller<'_, State>| {
                caller.data().input.len() as i32
            })
            .map_err(io::Error::other)?;
        linker
            .func_wrap(
                namespace,
                "input_copy",
                |mut caller: Caller<'_, State>, pointer: u32| {
                    let size = caller.data().input.len();
                    if size > caller.data().write_budget {
                        return -1;
                    }
                    caller.data_mut().write_budget =
                        caller.data().write_budget.saturating_sub(size.max(1));
                    let input = caller.data().input.clone();
                    let Some(memory) = memory(&caller) else {
                        return -1;
                    };
                    memory
                        .write(&mut caller, pointer as usize, &input)
                        .map_or(-1, |_| input.len() as i32)
                },
            )
            .map_err(io::Error::other)?;
        linker
            .func_wrap(
                namespace,
                "message",
                |caller: Caller<'_, State>, pointer: u32, length: u32| {
                    write_output(caller, pointer, length, false)
                },
            )
            .map_err(io::Error::other)?;
        linker
            .func_wrap(
                namespace,
                "replace",
                |caller: Caller<'_, State>, pointer: u32, length: u32| {
                    write_output(caller, pointer, length, true)
                },
            )
            .map_err(io::Error::other)?;
    }
    let instance = linker
        .instantiate(&mut store, &module)
        .map_err(io::Error::other)?
        .start(&mut store)
        .map_err(io::Error::other)?;
    instance
        .get_typed_func::<(), ()>(&store, "xenia_run")
        .or_else(|_| instance.get_typed_func::<(), ()>(&store, "veyra_run"))
        .map_err(io::Error::other)?
        .call(&mut store, ())
        .map_err(io::Error::other)?;
    let result = store.into_data().output;
    checked_output(result.message, result.replacement, grants)
}

fn checked_output(
    message: String,
    replacement: Option<String>,
    grants: Grants,
) -> io::Result<Output> {
    if replacement.is_some() && !grants.propose_edit {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "extension cannot propose edits",
        ));
    }
    if message.len() > TEXT_LIMIT
        || replacement
            .as_ref()
            .is_some_and(|s| s.len() > TEXT_LIMIT * 2)
    {
        return Err(invalid("extension output exceeds the size limit"));
    }
    Ok(Output {
        message,
        replacement,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lua_has_no_io_and_checks_edit_grants() {
        let script = br#"assert(io == nil and os == nil and load == nil and require == nil)
            return {message = document:upper(), replacement = document:upper()}"#;
        assert!(lua(script, "xenia", Grants::default()).is_err());
        let result = lua(
            script,
            "xenia",
            Grants {
                read_document: true,
                propose_edit: true,
            },
        )
        .unwrap();
        assert_eq!(result.replacement.as_deref(), Some("XENIA"));
        assert!(lua(b"while true do end", "", Grants::default()).is_err());
    }

    #[test]
    fn wasm_has_explicit_imports_and_a_budget() {
        let code = br#"(module
            (import "xenia" "message" (func $message (param i32 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 0) "Xenia")
            (func (export "xenia_run") i32.const 0 i32.const 5 call $message drop))"#;
        assert_eq!(wasm(code, "", Grants::default()).unwrap().message, "Xenia");
        let old_code = str::from_utf8(code)
            .unwrap()
            .replace("xenia_run", "veyra_run")
            .replace("\"xenia\"", "\"veyra\"");
        assert_eq!(
            wasm(old_code.as_bytes(), "", Grants::default())
                .unwrap()
                .message,
            "Xenia"
        );
        let loop_code = br#"(module (func (export "xenia_run") (loop $start br $start)))"#;
        assert!(wasm(loop_code, "", Grants::default()).is_err());
    }
}
