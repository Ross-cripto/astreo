use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

// macOS O_EXLOCK acquires a kernel lock during open and releases it when the file drops.
#[cfg(target_os = "macos")]
const O_EXLOCK: i32 = 0x0000_0020;
#[cfg(not(target_os = "macos"))]
compile_error!("the stores' cross-process lock relies on macOS O_EXLOCK");

pub(crate) fn store_lock(directory: &Path) -> io::Result<File> {
    fs::create_dir_all(directory)?;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .custom_flags(O_EXLOCK)
        .open(directory.join(".lock"))
}

pub(crate) fn support_directory() -> io::Result<PathBuf> {
    dirs::data_local_dir().ok_or_else(|| io::Error::other("No se encontró Application Support"))
}

pub(crate) fn worktree_is_gone(worktree: &Path) -> io::Result<bool> {
    match fs::metadata(worktree) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let Some(parent) = worktree.parent() else {
                return Ok(false);
            };
            match fs::metadata(parent) {
                Ok(metadata) => Ok(metadata.is_dir()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn validate_relative(path: &Path) -> io::Result<()> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(io::Error::other("La ruta debe ser relativa al worktree"));
    }
    Ok(())
}

pub(crate) fn atomic_write(location: &Path, contents: &[u8]) -> io::Result<()> {
    let parent = location
        .parent()
        .ok_or_else(|| io::Error::other("Ruta inválida"))?;
    fs::create_dir_all(parent)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temporary = location.with_extension(format!("{}.{nonce}.tmp", std::process::id()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&temporary, location)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result.map_err(|error| io::Error::other(format!("{}: {error}", location.display())))
}

pub(crate) fn quarantine(location: &Path) -> io::Result<()> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs();
    let mut bad = location.with_extension(format!("json.bad-{seconds}"));
    let mut collision = 0;
    while bad.exists() {
        collision += 1;
        bad = location.with_extension(format!("json.bad-{seconds}-{collision}"));
    }
    fs::rename(location, bad)
}

// Pruning must not remove a snapshot between its write and the index commit.
static STORE_WRITE_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn lock_store_writes() -> io::Result<MutexGuard<'static, ()>> {
    STORE_WRITE_LOCK
        .lock()
        .map_err(|_| io::Error::other("No se pudieron bloquear los datos guardados"))
}

pub(crate) enum ReadIndex<Index> {
    Present(Index),
    Missing,
    Recovered(String),
}

pub(crate) fn read_index<Index>(
    location: &Path,
    parse: impl FnOnce(&[u8]) -> io::Result<Index>,
) -> io::Result<ReadIndex<Index>> {
    let bytes = match fs::read(location) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(ReadIndex::Missing),
        Err(error) => return Err(error),
    };
    match parse(&bytes) {
        Ok(index) => Ok(ReadIndex::Present(index)),
        Err(error) => {
            quarantine(location).map_err(|quarantine_error| {
                io::Error::other(format!("{error}; {quarantine_error}"))
            })?;
            Ok(ReadIndex::Recovered(error.to_string()))
        }
    }
}

pub(crate) fn lock_and_read_index<Index>(
    location: &Path,
    parse: impl FnOnce(&[u8]) -> io::Result<Index>,
) -> io::Result<(File, io::Result<ReadIndex<Index>>)> {
    let directory = location
        .parent()
        .ok_or_else(|| io::Error::other("Ruta inválida"))?;
    let lock = store_lock(directory)?;
    Ok((lock, read_index(location, parse)))
}

pub(crate) fn prune_directory(
    root: &Path,
    warning_prefix: Option<&str>,
    mut prune_entry: impl FnMut(&Path) -> io::Result<(bool, Vec<String>)>,
) -> io::Result<(usize, Vec<String>)> {
    if !root.try_exists()? {
        return Ok((0, Vec::new()));
    }
    let _file_lock = store_lock(root)?;
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((0, Vec::new())),
        Err(error) => return Err(error),
    };
    let mut removed = 0;
    let mut warnings = Vec::new();
    for entry in entries {
        let result = entry
            .map(|entry| entry.path())
            .and_then(|path| prune_entry(&path));
        match result {
            Ok((entry_removed, entry_warnings)) => {
                removed += usize::from(entry_removed);
                warnings.extend(entry_warnings);
            }
            Err(error) => warnings.push(match warning_prefix {
                Some(prefix) => format!("{prefix}: {error}"),
                None => error.to_string(),
            }),
        }
    }
    Ok((removed, warnings))
}

pub(crate) const NOTICE_SEPARATOR: &str = " · ";

pub(crate) fn join_notices(previous: Option<String>, message: Option<String>) -> Option<String> {
    match (previous, message) {
        (Some(previous), Some(message)) => Some(format!("{previous}{NOTICE_SEPARATOR}{message}")),
        (previous, None) => previous,
        (None, message) => message,
    }
}

#[cfg(test)]
pub(crate) fn block_store_directory(directory: &Path) {
    fs::remove_dir_all(directory).unwrap();
    fs::write(directory, "blocked").unwrap();
}
