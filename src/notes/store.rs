use super::{Anchor, IllegalTransition, Note, NoteEvent, NoteState, can_edit, transition};
use crate::{
    seen::ContentIdentity,
    support::{
        ReadIndex, atomic_write, join_notices, lock_and_read_index, lock_store_writes,
        prune_directory, read_index, support_directory, validate_relative, worktree_is_gone,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct NewNote {
    pub id: u64,
    pub path: PathBuf,
    pub anchor: Anchor,
    pub body: String,
    pub at: u64,
}

#[derive(Clone, Debug)]
pub enum NoteOp {
    Add(NewNote),
    Edit { id: u64, body: String, at: u64 },
    Apply { id: u64, event: NoteEvent, at: u64 },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rejected {
    MissingNote,
    NotEditable,
    Illegal(IllegalTransition),
    EmptyBody,
    InvalidPath,
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNote => {
                formatter.write_str("Una nota ya no existe; no se aplicó el cambio")
            }
            Self::NotEditable => formatter.write_str("Solo se pueden editar notas abiertas"),
            Self::Illegal(error) => error.fmt(formatter),
            Self::EmptyBody => formatter.write_str("La nota no puede estar vacía"),
            Self::InvalidPath => {
                formatter.write_str("La ruta de la nota debe ser relativa al worktree")
            }
        }
    }
}
impl std::error::Error for Rejected {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Persistence {
    Disk,
    Memory(String),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ApplyReport {
    pub one_shot: Option<String>,
    pub status: Option<String>,
}

#[derive(Clone, Debug)]
pub struct NoteStore {
    worktree: PathBuf,
    location: PathBuf,
    notes: Vec<Note>,
    pending: Vec<NoteOp>,
    persistence: Persistence,
    notice: Option<String>,
}

enum CommitFailure {
    Read(io::Error),
    Write {
        error: io::Error,
        notes: Vec<Note>,
        operations: Vec<NoteOp>,
    },
}

#[derive(Serialize, Deserialize)]
struct Index {
    worktree: PathBuf,
    notes: Vec<Note>,
}

impl NoteStore {
    pub fn load(app: &str, worktree: &Path) -> io::Result<Self> {
        Self::load_in(&support_directory()?, app, worktree)
    }

    pub fn load_in(support: &Path, app: &str, worktree: &Path) -> io::Result<Self> {
        let _guard = lock_store_writes()?;
        validate_relative(Path::new(app))?;
        let directory = support.join(app).join("notes");
        let key = ContentIdentity::of(worktree.as_os_str().as_encoded_bytes()).hex();
        let location = directory.join(format!("{key}.json"));
        let (_file_lock, loaded_index) =
            lock_and_read_index(&location, |bytes| parse_index(bytes, worktree))?;
        let mut store = Self {
            worktree: worktree.into(),
            location,
            notes: Vec::new(),
            pending: Vec::new(),
            persistence: Persistence::Disk,
            notice: None,
        };
        match loaded_index {
            Ok(index) => store.accept_index(index),
            Err(error) => store.persistence = Persistence::Memory(memory_notice(&error)),
        }
        Ok(store)
    }

    pub fn memory(worktree: &Path, error: impl std::fmt::Display) -> Self {
        Self {
            worktree: worktree.into(),
            location: PathBuf::new(),
            notes: Vec::new(),
            pending: Vec::new(),
            persistence: Persistence::Memory(memory_notice(&error)),
            notice: None,
        }
    }

    pub fn location(&self) -> &Path {
        &self.location
    }

    pub fn pending_ops(&self) -> &[NoteOp] {
        &self.pending
    }

    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    pub fn worktree(&self) -> &Path {
        &self.worktree
    }

    pub fn persistence(&self) -> &Persistence {
        &self.persistence
    }

    pub fn is_open(&self, id: u64) -> bool {
        self.notes
            .iter()
            .any(|note| note.id == id && note.state == NoteState::Open)
    }

    fn notes_from_index(&mut self, index: ReadIndex<Index>) -> Vec<Note> {
        match index {
            ReadIndex::Present(index) => index.notes,
            ReadIndex::Missing => Vec::new(),
            ReadIndex::Recovered(error) => {
                self.add_notice(recovered_notice(&error));
                Vec::new()
            }
        }
    }

    fn accept_index(&mut self, index: ReadIndex<Index>) {
        self.notes = self.notes_from_index(index);
    }

    fn add_notice(&mut self, notice: String) {
        self.notice = join_notices(self.notice.take(), Some(notice));
    }

    fn current_notice(&mut self) -> ApplyReport {
        let status = match &self.persistence {
            Persistence::Disk => None,
            Persistence::Memory(reason) => {
                let stale = self
                    .worktree()
                    .join(".astreo/review.md")
                    .exists()
                    .then(|| ".astreo/review.md puede estar desactualizado".to_owned());
                join_notices(Some(reason.clone()), stale)
            }
        };
        ApplyReport {
            one_shot: self.take_notice(),
            status,
        }
    }

    pub fn apply(&mut self, op: &NoteOp) -> Result<(), Rejected> {
        apply(&mut self.notes, op)
    }

    pub fn apply_ops(&mut self, ops: &[NoteOp]) -> ApplyReport {
        if ops.is_empty() && self.pending.is_empty() {
            return self.current_notice();
        }
        let mut operations = self.pending.clone();
        operations.extend_from_slice(ops);
        let result = match lock_store_writes() {
            Ok(_guard) => self.commit(&operations),
            Err(error) => Err(CommitFailure::Read(error)),
        };
        match result {
            Ok(()) => {
                self.pending.clear();
                self.persistence = Persistence::Disk;
            }
            Err(CommitFailure::Read(error)) => {
                for op in ops {
                    match self.apply(op) {
                        Ok(()) => self.pending.push(op.clone()),
                        Err(rejected) => self.add_notice(rejected.to_string()),
                    }
                }
                self.persistence = Persistence::Memory(memory_notice(&error));
            }
            Err(CommitFailure::Write {
                error,
                notes,
                operations,
            }) => {
                self.notes = notes;
                self.pending = operations;
                self.persistence = Persistence::Memory(memory_notice(&error));
            }
        }
        self.current_notice()
    }

    fn commit(&mut self, ops: &[NoteOp]) -> Result<(), CommitFailure> {
        if self.location.as_os_str().is_empty() {
            return Err(CommitFailure::Read(io::Error::other(
                "No se encontró Application Support",
            )));
        }
        let (_file_lock, loaded_index) =
            lock_and_read_index(&self.location, |bytes| parse_index(bytes, &self.worktree))
                .map_err(CommitFailure::Read)?;
        let mut notes = self.notes_from_index(loaded_index.map_err(CommitFailure::Read)?);
        let mut operations = Vec::new();
        for op in ops {
            match apply(&mut notes, op) {
                Ok(()) => operations.push(op.clone()),
                Err(rejected) => self.add_notice(rejected.to_string()),
            }
        }
        let bytes = serde_json::to_vec_pretty(&Index {
            worktree: self.worktree.clone(),
            notes: notes.clone(),
        })
        .map_err(io::Error::from)
        .map_err(CommitFailure::Read)?;
        if let Err(error) = atomic_write(&self.location, &bytes) {
            return Err(CommitFailure::Write {
                error,
                notes,
                operations,
            });
        }
        self.notes = notes;
        Ok(())
    }

    pub fn prune_missing_worktrees(app: &str) -> io::Result<(usize, Vec<String>)> {
        Self::prune_in(&support_directory()?, app)
    }

    pub fn prune_in(support: &Path, app: &str) -> io::Result<(usize, Vec<String>)> {
        let _guard = lock_store_writes()?;
        validate_relative(Path::new(app))?;
        prune_directory(&support.join(app).join("notes"), Some("Notas"), |path| {
            prune_entry(path).map(|removed| (removed, Vec::new()))
        })
    }
}

fn apply(notes: &mut Vec<Note>, op: &NoteOp) -> Result<(), Rejected> {
    match op {
        NoteOp::Add(new_note) => {
            validate_relative(&new_note.path).map_err(|_| Rejected::InvalidPath)?;
            validate_body(&new_note.body)?;
            if notes
                .iter()
                .any(|existing| same_new_note(existing, new_note))
            {
                return Ok(());
            }
            let mut id = new_note.id;
            while notes.iter().any(|existing| existing.id == id) {
                id = id.wrapping_add(1);
            }
            notes.push(Note {
                id,
                path: new_note.path.clone(),
                anchor: new_note.anchor.clone(),
                body: new_note.body.clone(),
                state: NoteState::Open,
                created_at: new_note.at,
                updated_at: new_note.at,
            });
        }
        NoteOp::Edit { id, body, at } => {
            let note = notes
                .iter_mut()
                .find(|note| note.id == *id)
                .ok_or(Rejected::MissingNote)?;
            if !can_edit(note.state) {
                return Err(Rejected::NotEditable);
            }
            validate_body(body)?;
            note.body = body.clone();
            note.updated_at = *at;
        }
        NoteOp::Apply { id, event, at } => {
            let index = notes
                .iter()
                .position(|note| note.id == *id)
                .ok_or(Rejected::MissingNote)?;
            match transition(notes[index].state, *event).map_err(Rejected::Illegal)? {
                Some(state) => {
                    notes[index].state = state;
                    notes[index].updated_at = *at;
                }
                None => {
                    notes.remove(index);
                }
            }
        }
    }
    Ok(())
}

fn same_new_note(existing: &Note, new_note: &NewNote) -> bool {
    existing.id == new_note.id
        && existing.path == new_note.path
        && existing.anchor == new_note.anchor
        && existing.created_at == new_note.at
}

fn validate_body(body: &str) -> Result<(), Rejected> {
    if body.trim().is_empty() {
        return Err(Rejected::EmptyBody);
    }
    Ok(())
}

fn recovered_notice(error: &str) -> String {
    format!("No se pudieron leer tus notas ({error}); se guardarán de nuevo desde ahora")
}

fn memory_notice(error: &impl std::fmt::Display) -> String {
    format!("Notas en memoria; no se pudieron guardar: {error}")
}

fn parse_index(bytes: &[u8], worktree: &Path) -> io::Result<Index> {
    let index: Index = serde_json::from_slice(bytes)?;
    if index.worktree != worktree {
        return Err(io::Error::other(
            "El índice de notas pertenece a otro worktree",
        ));
    }
    let mut ids = std::collections::HashSet::new();
    for note in &index.notes {
        validate_relative(&note.path)?;
        if !ids.insert(note.id) {
            return Err(io::Error::other("Identificador de nota duplicado"));
        }
    }
    Ok(index)
}

fn prune_entry(path: &Path) -> io::Result<bool> {
    if path.extension().is_none_or(|extension| extension != "json") {
        return Ok(false);
    }
    let index = match read_index(path, |bytes| {
        let index: Index = serde_json::from_slice(bytes)?;
        parse_index(bytes, &index.worktree)
    })? {
        ReadIndex::Present(index) => index,
        ReadIndex::Recovered(error) => return Err(io::Error::other(error)),
        ReadIndex::Missing => return Err(io::Error::from(io::ErrorKind::NotFound)),
    };
    if worktree_is_gone(&index.worktree)? {
        fs::remove_file(path)?;
        return Ok(true);
    }
    Ok(false)
}
