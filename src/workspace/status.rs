use super::path_from_bytes;
use std::{collections::HashMap, io, path::PathBuf};

const ORDINARY_FIELDS: usize = 9;
const RENAMED_FIELDS: usize = 10;
const UNMERGED_FIELDS: usize = 11;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed { from: PathBuf },
    Untracked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path: PathBuf,
    pub kind: ChangeKind,
}

fn kind_for(record_type: u8, status: &[u8]) -> ChangeKind {
    if status.contains(&b'D') {
        return ChangeKind::Deleted;
    }
    if record_type == b'?' {
        return ChangeKind::Untracked;
    }
    if status.contains(&b'A') {
        return ChangeKind::Added;
    }
    ChangeKind::Modified
}

fn merge_change(
    changes: &mut Vec<FileChange>,
    indices: &mut HashMap<PathBuf, usize>,
    change: FileChange,
) {
    if let Some(index) = indices.get(&change.path) {
        let previous = &mut changes[*index];
        if matches!(
            (&previous.kind, &change.kind),
            (ChangeKind::Deleted, ChangeKind::Untracked)
                | (ChangeKind::Untracked, ChangeKind::Deleted)
        ) {
            previous.kind = ChangeKind::Modified;
        }
        return;
    }
    indices.insert(change.path.clone(), changes.len());
    changes.push(change);
}

pub fn parse_status(output: &[u8]) -> io::Result<Vec<FileChange>> {
    let mut records = output.split(|byte| *byte == 0);
    let mut changes = Vec::new();
    let mut indices = HashMap::new();
    while let Some(record) = records.next() {
        let Some(&record_type) = record.first() else {
            continue;
        };
        let change = match record_type {
            b'1' | b'2' | b'u' => {
                let fields_count = match record_type {
                    b'2' => RENAMED_FIELDS,
                    b'u' => UNMERGED_FIELDS,
                    _ => ORDINARY_FIELDS,
                };
                let fields: Vec<_> = record.splitn(fields_count, |byte| *byte == b' ').collect();
                if fields.len() != fields_count || fields[1].len() != 2 {
                    return Err(io::Error::other("Registro porcelain v2 inválido"));
                }
                let mut kind = kind_for(record_type, fields[1]);
                let mut path = path_from_bytes(fields[fields_count - 1]);
                if record_type == b'2' {
                    let from = records
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or_else(|| io::Error::other("Rename sin origen"))?;
                    if fields[1][1] == b'D' && fields[8].starts_with(b"C") {
                        continue;
                    }
                    if fields[1][1] == b'D' && fields[8].starts_with(b"R") {
                        path = path_from_bytes(from);
                        kind = ChangeKind::Deleted;
                    } else {
                        kind = ChangeKind::Renamed {
                            from: path_from_bytes(from),
                        };
                    }
                }
                FileChange { path, kind }
            }
            b'?' => {
                let path = record
                    .get(2..)
                    .filter(|path| !path.is_empty())
                    .ok_or_else(|| io::Error::other("Registro sin ruta"))?;
                FileChange {
                    path: path_from_bytes(path),
                    kind: kind_for(record_type, &[]),
                }
            }
            b'!' | b'#' => continue,
            _ => {
                return Err(io::Error::other(
                    "Tipo de registro porcelain v2 desconocido",
                ));
            }
        };
        merge_change(&mut changes, &mut indices, change);
    }
    Ok(changes)
}
