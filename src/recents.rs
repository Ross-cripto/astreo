use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_RECENTS: usize = 12;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Recent {
    pub path: PathBuf,
    pub last_opened: u64,
}

pub struct Recents {
    pub entries: Vec<Recent>,
    pub notice: Option<String>,
    location: PathBuf,
}

fn path_error(path: &Path, error: impl std::fmt::Display) -> io::Error {
    io::Error::other(format!("{}: {error}", path.display()))
}

fn timestamp(location: &Path) -> io::Result<std::time::Duration> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| path_error(location, error))
}

fn corrupt_notice(bad_location: &Path, error: &serde_json::Error) -> String {
    format!(
        "Recientes dañados: {error} (línea {}, columna {}); copia en {}",
        error.line(),
        error.column(),
        bad_location.display()
    )
}

fn write_atomically(temporary: &Path, location: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)
        .map_err(|error| path_error(temporary, error))?;
    file.write_all(contents)
        .map_err(|error| path_error(temporary, error))?;
    file.sync_all()
        .map_err(|error| path_error(temporary, error))?;
    fs::rename(temporary, location).map_err(|error| path_error(location, error))
}

impl Recents {
    pub fn load(app_name: &str) -> io::Result<Self> {
        let support = dirs::data_local_dir().ok_or_else(|| {
            io::Error::other(format!(
                "{app_name}/recents.json: No se encontró Application Support"
            ))
        })?;
        Self::load_from(support.join(app_name).join("recents.json"))
    }

    pub fn load_from(location: PathBuf) -> io::Result<Self> {
        let mut notice = None;
        let mut entries: Vec<Recent> = match fs::read(&location) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(entries) => entries,
                Err(error) => {
                    let bad_location = location.with_extension("json.bad");
                    match fs::rename(&location, &bad_location) {
                        Ok(()) => (),
                        Err(rename_error) if rename_error.kind() == io::ErrorKind::NotFound => (),
                        Err(rename_error) => {
                            return Err(path_error(
                                &location,
                                format!("{}: {rename_error}", bad_location.display()),
                            ));
                        }
                    }
                    notice = Some(corrupt_notice(&bad_location, &error));
                    Vec::new()
                }
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(path_error(&location, error)),
        };
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.last_opened));
        entries.truncate(MAX_RECENTS);
        Ok(Self {
            entries,
            notice,
            location,
        })
    }

    pub fn record(&mut self, path: &Path) -> io::Result<()> {
        let mut entries = self.entries.clone();
        entries.retain(|entry| entry.path != path);
        entries.insert(
            0,
            Recent {
                path: path.to_owned(),
                last_opened: timestamp(&self.location)?.as_secs(),
            },
        );
        entries.truncate(MAX_RECENTS);
        if let Some(parent) = self.location.parent() {
            fs::create_dir_all(parent).map_err(|error| path_error(&self.location, error))?;
        }
        let nonce = timestamp(&self.location)?.as_nanos();
        let temporary = self
            .location
            .with_extension(format!("json.{}.{nonce}.tmp", std::process::id()));
        let contents = serde_json::to_vec_pretty(&entries)
            .map_err(|error| path_error(&self.location, error))?;
        let result = write_atomically(&temporary, &self.location, &contents);
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        } else {
            self.entries = entries;
        }
        result
    }
}
