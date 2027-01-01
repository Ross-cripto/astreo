use crate::support::{
    ReadIndex, atomic_write, lock_and_read_index, lock_store_writes, prune_directory, read_index,
    store_lock, support_directory, validate_relative, worktree_is_gone,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContentIdentity(u64);

impl ContentIdentity {
    pub fn of(bytes: &[u8]) -> Self {
        let mut hash = 0xcbf29ce484222325_u64;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        Self(hash)
    }

    pub fn hex(self) -> String {
        format!("{:016x}", self.0)
    }

    pub fn metadata(length: u64, modified: Option<SystemTime>) -> Self {
        let nanos = modified
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_nanos());
        let mut bytes = length.to_le_bytes().to_vec();
        bytes.extend_from_slice(&nanos.to_le_bytes());
        Self::of(&bytes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewState {
    Pending,
    Seen,
    Changed,
}

impl ReviewState {
    pub fn is_seen(self) -> bool {
        self == Self::Seen
    }
    pub fn is_changed(self) -> bool {
        self == Self::Changed
    }
    pub fn is_pending(self) -> bool {
        self == Self::Pending
    }
    pub fn mark_event(self) -> MarkEvent {
        if self.is_seen() {
            MarkEvent::Unmark
        } else {
            MarkEvent::Mark
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkEvent {
    Mark,
    Unmark,
}

impl From<MarkEvent> for ReviewEvent {
    fn from(event: MarkEvent) -> Self {
        match event {
            MarkEvent::Mark => Self::Mark,
            MarkEvent::Unmark => Self::Unmark,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordMatch {
    NoRecord,
    Equal,
    Different,
}

impl RecordMatch {
    pub fn for_record(record: Option<&SeenRecord>, identity: ContentIdentity) -> Self {
        match record {
            None => Self::NoRecord,
            Some(record) if record.identity == identity.hex() => Self::Equal,
            Some(_) => Self::Different,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewEvent {
    Mark,
    Unmark,
    Scanned { matches_record: RecordMatch },
}

const TRANSITIONS: &[(ReviewState, ReviewEvent, ReviewState)] = &[
    (ReviewState::Pending, ReviewEvent::Mark, ReviewState::Seen),
    (
        ReviewState::Pending,
        ReviewEvent::Scanned {
            matches_record: RecordMatch::Equal,
        },
        ReviewState::Seen,
    ),
    (
        ReviewState::Pending,
        ReviewEvent::Scanned {
            matches_record: RecordMatch::Different,
        },
        ReviewState::Changed,
    ),
    (ReviewState::Seen, ReviewEvent::Unmark, ReviewState::Pending),
    (
        ReviewState::Seen,
        ReviewEvent::Scanned {
            matches_record: RecordMatch::Different,
        },
        ReviewState::Changed,
    ),
    (ReviewState::Changed, ReviewEvent::Mark, ReviewState::Seen),
    (
        ReviewState::Changed,
        ReviewEvent::Scanned {
            matches_record: RecordMatch::Equal,
        },
        ReviewState::Seen,
    ),
];

#[derive(Debug, PartialEq, Eq)]
pub struct IllegalTransition;
impl std::fmt::Display for IllegalTransition {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Transición de revisión no permitida")
    }
}
impl std::error::Error for IllegalTransition {}

pub fn transition(
    from: ReviewState,
    event: &ReviewEvent,
) -> Result<ReviewState, IllegalTransition> {
    TRANSITIONS
        .iter()
        .find(|(source, candidate, _)| *source == from && candidate == event)
        .map(|(_, _, destination)| *destination)
        .ok_or(IllegalTransition)
}

pub fn derive(record: Option<&SeenRecord>, identity: ContentIdentity) -> ReviewState {
    let matches_record = RecordMatch::for_record(record, identity);
    if matches_record == RecordMatch::NoRecord {
        return ReviewState::Pending;
    }
    transition(
        ReviewState::Pending,
        &ReviewEvent::Scanned { matches_record },
    )
    .unwrap_or_else(|error| {
        eprintln!("Vistos: {matches_record:?}: {error}");
        ReviewState::Pending
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeenRecord {
    pub identity: String,
    pub seen_at: u64,
    pub snapshot: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Index {
    worktree: PathBuf,
    records: BTreeMap<PathBuf, SeenRecord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IndexStatus {
    Ready,
    Unreadable,
    Recovered,
}

#[derive(Clone, Debug)]
pub struct SeenStore {
    pub worktree: PathBuf,
    location: PathBuf,
    records: BTreeMap<PathBuf, SeenRecord>,
    pending: BTreeMap<PathBuf, Option<SeenRecord>>,
    status: IndexStatus,
    pub notice: Option<String>,
    pub persist: bool,
}

impl SeenStore {
    pub fn load(app_name: &str, worktree: &Path) -> io::Result<Self> {
        Self::load_in(&support_directory()?, app_name, worktree)
    }

    pub fn load_in(support: &Path, app_name: &str, worktree: &Path) -> io::Result<Self> {
        let _guard = lock_store_writes()?;
        validate_relative(Path::new(app_name))?;
        let key = ContentIdentity::of(worktree.as_os_str().as_encoded_bytes()).hex();
        let location = support
            .join(app_name)
            .join("seen")
            .join(format!("{key}.json"));
        let (_file_lock, loaded_index) =
            lock_and_read_index(&location, |bytes| parse_index(bytes, worktree))?;
        let mut store = Self {
            worktree: worktree.to_owned(),
            location,
            records: BTreeMap::new(),
            pending: BTreeMap::new(),
            status: IndexStatus::Ready,
            notice: None,
            persist: true,
        };
        match loaded_index {
            Ok(ReadIndex::Present(index)) => store.records = index.records,
            Ok(ReadIndex::Missing) => (),
            Ok(ReadIndex::Recovered(error)) => {
                store.status = IndexStatus::Recovered;
                store.persist = false;
                store.notice = Some(load_notice(&error));
            }
            Err(error) => {
                store.status = IndexStatus::Unreadable;
                store.persist = false;
                store.notice = Some(memory_notice(&error));
            }
        }
        Ok(store)
    }

    pub fn memory(worktree: &Path, error: impl std::fmt::Display) -> Self {
        Self {
            worktree: worktree.to_owned(),
            location: PathBuf::new(),
            records: BTreeMap::new(),
            pending: BTreeMap::new(),
            status: IndexStatus::Unreadable,
            notice: Some(load_notice(&error)),
            persist: false,
        }
    }

    pub fn records(&self) -> &BTreeMap<PathBuf, SeenRecord> {
        &self.records
    }
    pub fn record(&self, path: &Path) -> Option<&SeenRecord> {
        self.records.get(path)
    }
    pub fn location(&self) -> &Path {
        &self.location
    }

    fn save(&self, records: &BTreeMap<PathBuf, SeenRecord>) -> io::Result<()> {
        if self.location.as_os_str().is_empty() {
            return Err(io::Error::other("No se encontró Application Support"));
        }
        let contents = serde_json::to_vec_pretty(&Index {
            worktree: self.worktree.clone(),
            records: records.clone(),
        })?;
        atomic_write(&self.location, &contents)
    }

    fn transaction_lock(&self) -> io::Result<Option<File>> {
        if self.location.as_os_str().is_empty() {
            return Ok(None);
        }
        let directory = self
            .location
            .parent()
            .ok_or_else(|| io::Error::other("Ruta de visto inválida"))?;
        store_lock(directory).map(Some)
    }

    fn refresh_records(&mut self) -> bool {
        if self.location.as_os_str().is_empty() {
            return false;
        }
        let records = match read_index(&self.location, |bytes| parse_index(bytes, &self.worktree)) {
            Ok(ReadIndex::Present(index)) => index.records,
            Ok(ReadIndex::Missing) => BTreeMap::new(),
            Ok(ReadIndex::Recovered(error)) => {
                self.records = records_with_pending(BTreeMap::new(), &self.pending);
                self.status = IndexStatus::Recovered;
                self.persist = false;
                self.notice = Some(load_notice(&error));
                return true;
            }
            Err(error) => {
                self.status = IndexStatus::Unreadable;
                self.persist = false;
                self.notice = Some(memory_notice(&error));
                return false;
            }
        };
        self.records = records_with_pending(records, &self.pending);
        self.status = IndexStatus::Ready;
        false
    }

    /// Keeps a mark in memory when the store cannot be locked, so the next save retries it.
    fn keep_unsaved(
        &mut self,
        path: &Path,
        record: Option<SeenRecord>,
        error: &io::Error,
    ) -> String {
        self.persist = false;
        self.keep_pending(path, record);
        memory_notice(error)
    }

    fn keep_pending(&mut self, path: &Path, record: Option<SeenRecord>) {
        match &record {
            Some(record) => {
                self.records.insert(path.to_owned(), record.clone());
            }
            None => {
                self.records.remove(path);
            }
        }
        self.pending.insert(path.to_owned(), record);
    }

    fn commit_records(&mut self, records: BTreeMap<PathBuf, SeenRecord>) -> io::Result<()> {
        self.save(&records)?;
        self.records = records;
        self.pending.clear();
        self.persist = true;
        self.status = IndexStatus::Ready;
        self.notice = None;
        Ok(())
    }

    pub fn mark(
        &mut self,
        path: &Path,
        identity: ContentIdentity,
        snapshot: Option<&[u8]>,
    ) -> io::Result<Option<String>> {
        let _guard = lock_store_writes()?;
        validate_relative(path)?;
        let mut record = SeenRecord {
            identity: identity.hex(),
            seen_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_secs(),
            snapshot: None,
        };
        let _file_lock = match self.transaction_lock() {
            Ok(lock) => lock,
            Err(error) => return Ok(Some(self.keep_unsaved(path, Some(record), &error))),
        };
        let recovered_index = self.refresh_records();
        let previous_snapshot = self.record(path).and_then(|record| record.snapshot.clone());
        if recovered_index {
            self.keep_pending(path, Some(record));
            return Ok(self.notice.clone());
        }
        if let Some(bytes) = snapshot {
            let name = format!(
                "{}-{}.snap",
                ContentIdentity::of(path.as_os_str().as_encoded_bytes()).hex(),
                identity.hex()
            );
            let saved = if self.location.as_os_str().is_empty() {
                Err(io::Error::other("No se encontró Application Support"))
            } else {
                atomic_write(&self.location.with_extension("").join(&name), bytes)
            };
            match saved {
                Ok(()) => record.snapshot = Some(name),
                Err(error) if self.persist => return Err(error),
                Err(error) => {
                    self.keep_pending(path, Some(record));
                    return Ok(Some(memory_notice(&error)));
                }
            }
        }
        if self.status == IndexStatus::Unreadable {
            self.keep_pending(path, Some(record));
            return Ok(self.notice.clone());
        }
        let snapshot_name = record.snapshot.clone();
        let mut records = self.records.clone();
        records.insert(path.to_owned(), record.clone());
        if let Err(error) = self.commit_records(records) {
            if self.persist {
                return Err(error);
            }
            self.keep_pending(path, Some(record));
            return Ok(Some(memory_notice(&error)));
        }
        let obsolete =
            previous_snapshot.filter(|previous| Some(previous) != snapshot_name.as_ref());
        Ok(self.remove_snapshot(obsolete))
    }

    pub fn unmark(&mut self, path: &Path) -> io::Result<Option<String>> {
        let _guard = lock_store_writes()?;
        validate_relative(path)?;
        let _file_lock = match self.transaction_lock() {
            Ok(lock) => lock,
            Err(error) => return Ok(Some(self.keep_unsaved(path, None, &error))),
        };
        let recovered_index = self.refresh_records();
        if recovered_index || self.status == IndexStatus::Unreadable {
            self.keep_pending(path, None);
            return Ok(self.notice.clone());
        }
        let mut records = self.records.clone();
        let removed = records.remove(path);
        if let Err(error) = self.commit_records(records) {
            if self.persist {
                return Err(error);
            }
            self.keep_pending(path, None);
            return Ok(Some(memory_notice(&error)));
        }
        Ok(self.remove_snapshot(removed.and_then(|record| record.snapshot)))
    }

    fn remove_snapshot(&self, name: Option<String>) -> Option<String> {
        let name = name?;
        match fs::remove_file(self.location.with_extension("").join(name)) {
            Ok(()) => None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => Some(format!(
                "Visto guardado; no se pudo quitar la copia anterior: {error}"
            )),
        }
    }

    pub fn discard_snapshot(&mut self, path: &Path) -> io::Result<Option<String>> {
        let _guard = lock_store_writes()?;
        validate_relative(path)?;
        // Without the lock the copy is kept: discarding is never worth risking another process's write.
        let _file_lock = match self.transaction_lock() {
            Ok(lock) => lock,
            Err(error) => return Ok(Some(memory_notice(&error))),
        };
        let previous_snapshot = self.record(path).and_then(|record| record.snapshot.clone());
        self.refresh_records();
        if self
            .record(path)
            .and_then(|record| record.snapshot.as_ref())
            != previous_snapshot.as_ref()
        {
            return Ok(None);
        }
        let mut records = self.records.clone();
        let removed = records
            .get_mut(path)
            .and_then(|record| record.snapshot.take());
        let pending_record = records.get(path).cloned();
        if self.status == IndexStatus::Unreadable {
            self.keep_pending(path, pending_record);
            return Ok(self.notice.clone());
        }
        if let Err(error) = self.commit_records(records) {
            self.keep_pending(path, pending_record);
            self.persist = false;
            return Err(error);
        }
        Ok(self.remove_snapshot(removed))
    }

    pub fn snapshot(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        let Some(name) = self
            .record(path)
            .and_then(|record| record.snapshot.as_ref())
        else {
            return Ok(None);
        };
        validate_relative(Path::new(name))?;
        let bytes = fs::read(self.location.with_extension("").join(name))?;
        let record = self
            .record(path)
            .ok_or_else(|| io::Error::other("Falta el registro visto"))?;
        if ContentIdentity::of(&bytes).hex() != record.identity {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                SnapshotIdentityMismatch,
            ));
        }
        Ok(Some(bytes))
    }

    pub fn prune_missing_worktrees(app_name: &str) -> io::Result<(usize, Vec<String>)> {
        Self::prune_in(&support_directory()?, app_name)
    }

    pub fn prune_in(support: &Path, app_name: &str) -> io::Result<(usize, Vec<String>)> {
        let _guard = lock_store_writes()?;
        validate_relative(Path::new(app_name))?;
        let root = support.join(app_name).join("seen");
        prune_directory(&root, None, prune_entry)
    }
}

fn records_with_pending(
    mut records: BTreeMap<PathBuf, SeenRecord>,
    pending: &BTreeMap<PathBuf, Option<SeenRecord>>,
) -> BTreeMap<PathBuf, SeenRecord> {
    for (path, record) in pending {
        match record {
            Some(record) => {
                records.insert(path.clone(), record.clone());
            }
            None => {
                records.remove(path);
            }
        }
    }
    records
}

fn memory_notice(error: &impl std::fmt::Display) -> String {
    format!("Vistos en memoria; no se pudieron guardar: {error}")
}

fn load_notice(error: &impl std::fmt::Display) -> String {
    format!("No se pudieron leer tus vistos ({error}); se guardarán de nuevo desde ahora")
}

fn parse_index(bytes: &[u8], worktree: &Path) -> io::Result<Index> {
    let index: Index = serde_json::from_slice(bytes)?;
    if index.worktree != worktree {
        return Err(io::Error::other(
            "El índice de visto pertenece a otro worktree",
        ));
    }
    for (path, record) in &index.records {
        validate_relative(path)?;
        if let Some(snapshot) = &record.snapshot {
            validate_relative(Path::new(snapshot))?;
        }
    }
    Ok(index)
}

#[derive(Debug)]
struct SnapshotIdentityMismatch;

impl std::fmt::Display for SnapshotIdentityMismatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("La copia vista no coincide con su identidad")
    }
}

impl std::error::Error for SnapshotIdentityMismatch {}

pub fn should_discard_snapshot(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
        || error
            .get_ref()
            .is_some_and(|source| source.is::<SnapshotIdentityMismatch>())
}

const IDENTITY_HEX_LENGTH: usize = 16;

fn is_store_key(name: &str) -> bool {
    name.len() == IDENTITY_HEX_LENGTH && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn prune_entry(path: &Path) -> io::Result<(bool, Vec<String>)> {
    if path.extension().is_none_or(|extension| extension != "json") {
        let is_store_directory = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(is_store_key);
        if is_store_directory && path.is_dir() && !path.with_extension("json").try_exists()? {
            return remove_orphan_snapshots(path, &HashSet::new())
                .map(|warnings| (false, warnings));
        }
        return Ok((false, Vec::new()));
    }
    if !path
        .file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(is_store_key)
    {
        return Ok((false, Vec::new()));
    }
    let index = match read_index(path, |bytes| {
        let index: Index = serde_json::from_slice(bytes)?;
        parse_index(bytes, &index.worktree)
    })? {
        ReadIndex::Present(index) => index,
        ReadIndex::Recovered(error) => return Ok((false, vec![format!("Vistos: {error}")])),
        ReadIndex::Missing => return Err(io::Error::from(io::ErrorKind::NotFound)),
    };
    if worktree_is_gone(&index.worktree)? {
        let snapshots = path.with_extension("");
        if snapshots.try_exists()? {
            fs::remove_dir_all(snapshots)?;
        }
        fs::remove_file(path)?;
        return Ok((true, Vec::new()));
    }
    if !index.worktree.try_exists()? {
        return Ok((false, Vec::new()));
    }
    let referenced: HashSet<_> = index
        .records
        .values()
        .filter_map(|record| record.snapshot.as_deref())
        .collect();
    remove_orphan_snapshots(&path.with_extension(""), &referenced).map(|warnings| (false, warnings))
}

fn remove_orphan_snapshots(
    directory: &Path,
    referenced: &HashSet<&str>,
) -> io::Result<Vec<String>> {
    let snapshots = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut warnings = Vec::new();
    for entry in snapshots {
        let result = entry.and_then(|entry| {
            let snapshot = entry.path();
            if snapshot
                .extension()
                .is_some_and(|extension| extension == "snap")
                && !referenced.contains(entry.file_name().to_string_lossy().as_ref())
            {
                fs::remove_file(snapshot)?;
            }
            Ok(())
        });
        if let Err(error) = result {
            warnings.push(error.to_string());
        }
    }
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn snapshot_read_error_only_discards_missing_or_mismatched_copies() {
        for kind in [
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::Interrupted,
            io::ErrorKind::InvalidData,
            io::ErrorKind::Other,
        ] {
            assert!(!should_discard_snapshot(&io::Error::from(kind)));
        }
        assert!(should_discard_snapshot(&io::Error::from(
            io::ErrorKind::NotFound
        )));
        assert!(should_discard_snapshot(&io::Error::new(
            io::ErrorKind::InvalidData,
            SnapshotIdentityMismatch
        )));
    }

    #[test]
    fn file_lock_serializes_other_processes() {
        use std::{
            io::{BufRead, BufReader},
            process::{Command, Stdio},
            sync::mpsc,
            time::Duration,
        };
        const SUPPORT_ENV: &str = "ASTREO_TEST_SEEN_LOCK_SUPPORT";
        if let Some(support) = std::env::var_os(SUPPORT_ENV) {
            println!("LOCK_CHILD_READY");
            io::stdout().flush().unwrap();
            let mut store =
                SeenStore::load_in(Path::new(&support), "Astreo", Path::new("/repo")).unwrap();
            store
                .mark(
                    Path::new("child"),
                    ContentIdentity::of(b"child"),
                    Some(b"child"),
                )
                .unwrap();
            return;
        }
        let support = tempfile::tempdir().unwrap();
        let mut store = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        store
            .mark(Path::new("parent"), ContentIdentity::of(b"parent"), None)
            .unwrap();
        let lock = store_lock(store.location().parent().unwrap()).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "seen::tests::file_lock_serializes_other_processes",
                "--nocapture",
            ])
            .env(SUPPORT_ENV, support.path())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        loop {
            assert_ne!(
                output.read_line(&mut line).unwrap(),
                0,
                "child exited before attempting the transaction"
            );
            if line.contains("LOCK_CHILD_READY") {
                break;
            }
            line.clear();
        }
        let (sender, receiver) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            sender.send(child.wait().unwrap()).unwrap();
        });
        let early_exit = receiver.recv_timeout(Duration::from_millis(300));
        drop(lock);
        let exit = match early_exit {
            Ok(status) => status,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                receiver.recv_timeout(Duration::from_secs(10)).unwrap()
            }
            Err(error) => panic!("child failed: {error}"),
        };
        waiter.join().unwrap();
        assert!(exit.success());
        assert!(
            early_exit.is_err(),
            "another process bypassed the file lock"
        );
        let saved = SeenStore::load_in(support.path(), "Astreo", Path::new("/repo")).unwrap();
        assert_eq!(saved.records().len(), 2);
    }
}
