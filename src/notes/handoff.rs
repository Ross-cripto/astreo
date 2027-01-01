use super::export::is_astreo_review;
use crate::workspace::libc_flags;
use std::{
    fs::{self, DirEntry, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const OWNERSHIP_READ_LIMIT: u64 = 1024 * 1024;
const COMPARISON_BUFFER_SIZE: usize = 8192;

struct ExistingReview {
    file: fs::File,
    prefix: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HandoffOutcome {
    Written,
    Unchanged,
    Removed,
    Absent,
    Foreign,
}

/// The path was validated earlier, so the open itself must refuse a symlink or FIFO swapped in since.
fn read_existing_review(review: &Path) -> io::Result<ExistingReview> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc_flags::NOFOLLOW | libc_flags::NONBLOCK)
        .open(review)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("review.md debe ser un archivo regular"));
    }
    let mut prefix = Vec::new();
    (&mut file)
        .take(OWNERSHIP_READ_LIMIT)
        .read_to_end(&mut prefix)?;
    Ok(ExistingReview { file, prefix })
}

const TEMPORARY_PREFIX: &str = ".review.md.";
const TEMPORARY_SUFFIX: &str = ".tmp";

fn metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
fn validate_directory(path: &Path) -> io::Result<bool> {
    match metadata(path)? {
        Some(metadata) if metadata.is_dir() && !metadata.is_symlink() => Ok(true),
        Some(_) => Err(io::Error::other(format!(
            "{} debe ser un directorio real",
            path.display()
        ))),
        None => Ok(false),
    }
}
fn validate_file(path: &Path) -> io::Result<bool> {
    match metadata(path)? {
        Some(metadata) if metadata.is_file() && !metadata.is_symlink() => Ok(true),
        Some(_) => Err(io::Error::other(format!(
            "{} debe ser un archivo regular",
            path.display()
        ))),
        None => Ok(false),
    }
}
pub fn sync(
    worktree: &Path,
    common_dir: &Path,
    markdown: Option<&str>,
) -> io::Result<HandoffOutcome> {
    let directory = worktree.join(".astreo");
    let exists = validate_directory(&directory)?;
    let review = directory.join("review.md");
    let has_file = if exists {
        validate_file(&review)?
    } else {
        false
    };
    let mut existing = if has_file {
        let existing = read_existing_review(&review)?;
        if !is_astreo_review(&existing.prefix) {
            return Ok(HandoffOutcome::Foreign);
        }
        Some(existing)
    } else {
        None
    };
    match markdown {
        Some(text) => {
            ensure_excluded(common_dir)?;
            if !exists {
                fs::create_dir(&directory)?;
            }
            if let Some(ExistingReview { file, prefix }) = &mut existing
                && contents_match(file, prefix, text.as_bytes())?
            {
                return Ok(HandoffOutcome::Unchanged);
            }
            atomic_write(&review, text.as_bytes())?;
            Ok(HandoffOutcome::Written)
        }
        None => {
            if has_file {
                fs::remove_file(review)?;
            }
            if exists {
                remove_leftover_temporary_files(&directory)?;
                if fs::read_dir(&directory)?.next().is_none() {
                    fs::remove_dir(directory)?;
                }
            }
            Ok(if has_file {
                HandoffOutcome::Removed
            } else {
                HandoffOutcome::Absent
            })
        }
    }
}
fn contents_match(file: &mut fs::File, prefix: &[u8], expected: &[u8]) -> io::Result<bool> {
    if file.metadata()?.len() != expected.len() as u64 || !expected.starts_with(prefix) {
        return Ok(false);
    }
    let mut buffer = [0; COMPARISON_BUFFER_SIZE];
    for chunk in expected[prefix.len()..].chunks(COMPARISON_BUFFER_SIZE) {
        let actual = &mut buffer[..chunk.len()];
        file.read_exact(actual)?;
        if actual != chunk {
            return Ok(false);
        }
    }
    Ok(true)
}

fn ensure_excluded(common_dir: &Path) -> io::Result<()> {
    let directory = common_dir.join("info");
    if !validate_directory(&directory)? {
        fs::create_dir(&directory)?;
    }
    let exclude = directory.join("exclude");
    let mut content = if validate_file(&exclude)? {
        fs::read_to_string(&exclude)?
    } else {
        String::new()
    };
    if content
        .lines()
        .any(|line| matches!(line, ".astreo/" | "/.astreo/" | ".astreo" | "/.astreo"))
    {
        return Ok(());
    }
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(".astreo/\n");
    atomic_write(&exclude, content.as_bytes())
}
fn temporary_path(path: &Path) -> io::Result<PathBuf> {
    static NONCE: AtomicU64 = AtomicU64::new(0);
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("Nombre de archivo inválido"))?
        .to_string_lossy();
    Ok(path.with_file_name(format!(
        ".{name}.{}.{}{TEMPORARY_SUFFIX}",
        std::process::id(),
        NONCE.fetch_add(1, Ordering::Relaxed)
    )))
}
fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let temporary = temporary_path(path)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = (|| {
        file.write_all(contents)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}
pub fn save_markdown(path: &Path, text: &str) -> io::Result<()> {
    let is_markdown = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"));
    if !is_markdown {
        return Err(io::Error::other(
            "Elige un archivo .md para guardar las notas",
        ));
    }
    validate_file(path)?;
    atomic_write(path, text.as_bytes())
}

fn remove_leftover_temporary_files(directory: &Path) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if is_leftover_temporary(&entry)? {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn is_leftover_temporary(entry: &DirEntry) -> io::Result<bool> {
    let name = entry.file_name();
    let name = name.to_string_lossy();
    Ok(name.starts_with(TEMPORARY_PREFIX)
        && name.ends_with(TEMPORARY_SUFFIX)
        && entry.file_type()?.is_file())
}

#[cfg(test)]
mod tests {
    #[test]
    fn review_temporary_path_matches_cleanup_prefix() {
        let path = super::temporary_path(std::path::Path::new(".astreo/review.md")).unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(super::TEMPORARY_PREFIX));
        assert!(name.ends_with(super::TEMPORARY_SUFFIX));
    }

    #[test]
    fn existing_review_open_refuses_fifo_and_symlink_without_blocking() {
        let directory = tempfile::tempdir().unwrap();
        let fifo = directory.path().join("fifo.md");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(status.success());
        let link = directory.path().join("link.md");
        std::os::unix::fs::symlink(directory.path().join("target.md"), &link).unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let results = [&fifo, &link].map(|path| super::read_existing_review(path).is_err());
            let _ = sender.send(results);
        });
        let results = receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("opening a FIFO must not block");
        assert_eq!(results, [true, true]);
    }
}
