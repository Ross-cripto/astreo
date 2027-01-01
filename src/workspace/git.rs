use super::{MAX_FILE_BYTES, path_has_newline};
use std::{
    io::{self, Read, Write},
    ops::Range,
    path::{Path, PathBuf},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Output, Stdio},
};

pub const BATCH_BYTE_BUDGET: u64 = 64 * 1024 * 1024;
const BATCH_SLACK_BYTES: u64 = 64 * 1024;
const BATCH_READ_BUFFER_BYTES: usize = 8192;
const BATCH_TOO_LARGE: &str = "Respuesta de git mayor de lo esperado";

const ALLOWED_SUBCOMMANDS: &[&str] = &[
    "rev-parse",
    "status",
    "cat-file",
    "worktree",
    "branch",
    "config",
    "diff",
    "merge-base",
    "log",
    "rev-list",
    "for-each-ref",
];
const FILTER_CONFIG_ARGUMENTS: &[&str] = &[
    "config",
    "--null",
    "--name-only",
    "--get-regexp",
    r"^filter\.",
];

const REMOVED_ENVIRONMENT: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_EXTERNAL_DIFF",
    "GIT_PAGER",
    "GIT_ASKPASS",
    "GIT_SSH_COMMAND",
];

#[derive(Debug)]
pub struct GitContext {
    pub directory: PathBuf,
    overrides: Vec<(String, String)>,
}

impl GitContext {
    pub fn new(directory: &Path) -> io::Result<Self> {
        let mut overrides = Vec::new();
        for driver in filter_drivers(directory)? {
            overrides.extend([
                (format!("filter.{driver}.clean"), String::new()),
                (format!("filter.{driver}.smudge"), String::new()),
                (format!("filter.{driver}.process"), String::new()),
                (format!("filter.{driver}.required"), "false".into()),
            ]);
        }
        Ok(Self {
            directory: directory.to_owned(),
            overrides,
        })
    }

    fn command(&self, arguments: &[&str]) -> io::Result<Command> {
        command(&self.directory, arguments, &self.overrides)
    }

    pub fn run(&self, arguments: &[&str]) -> io::Result<Vec<u8>> {
        let output = self.command(arguments)?.output()?;
        if !output.status.success() {
            return Err(output_error(&output));
        }
        Ok(output.stdout)
    }
}

fn parse_filter_drivers(output: &[u8]) -> io::Result<Vec<String>> {
    let mut drivers = Vec::new();
    if output.is_empty() {
        return Ok(drivers);
    }
    let output = output
        .strip_suffix(&[0])
        .ok_or_else(|| io::Error::other("Respuesta de configuración git incompleta"))?;
    for entry in output.split(|byte| *byte == 0) {
        let entry = std::str::from_utf8(entry).map_err(io::Error::other)?;
        let entry = entry
            .strip_prefix("filter.")
            .ok_or_else(|| io::Error::other("Nombre de filtro git inválido"))?;
        if entry.is_empty() || entry.ends_with('.') {
            return Err(io::Error::other("Nombre de filtro git inválido"));
        }
        let Some((driver, _key)) = entry.rsplit_once('.') else {
            continue;
        };
        if driver.is_empty() {
            continue;
        }
        if !drivers.iter().any(|existing| existing == driver) {
            drivers.push(driver.to_owned());
        }
    }
    Ok(drivers)
}

fn filter_drivers(directory: &Path) -> io::Result<Vec<String>> {
    let output = command(directory, FILTER_CONFIG_ARGUMENTS, &[])?.output()?;
    if output.status.code() == Some(1) && output.stdout.is_empty() && output.stderr.is_empty() {
        return Ok(Vec::new());
    }
    if !output.status.success() {
        return Err(output_error(&output));
    }
    parse_filter_drivers(&output.stdout)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlobResult {
    Contents(Vec<u8>),
    TooLarge { bytes: u64 },
    Unreadable { reason: String },
}

pub const LOG_FORMAT: &str = "--format=%H%x1f%h%x1f%ct%x1f%s";
pub const REF_FORMAT: &str = "--format=%(refname)%00%(committerdate:unix)";

pub fn is_object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn valid_refname(value: &str) -> bool {
    let suffix = value
        .strip_prefix("refs/heads/")
        .or_else(|| value.strip_prefix("refs/remotes/origin/"));
    suffix.is_some_and(|suffix| !suffix.is_empty())
        && !value.contains("..")
        && !value.contains("@{")
        && !value.contains("//")
        && !value.ends_with(['/', '.'])
        && !value.chars().any(|character| {
            character.is_control() || character == ' ' || "\\~^:?*[".contains(character)
        })
        && !value.ends_with(".lock")
}

pub fn valid_hash_query(value: &str) -> bool {
    (4..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn valid_range(value: &str) -> bool {
    value.split_once("..").is_some_and(|(base, head)| {
        is_object_id(base) && is_object_id(head) && value == commit_range(base, head)
    })
}

pub fn commit_range(base: &str, head: &str) -> String {
    format!("{base}..{head}")
}

pub fn menu_commit_limit() -> String {
    format!("--max-count={}", super::compare::MAX_MENU_COMMITS)
}

#[derive(Debug, Eq, PartialEq)]
enum Lookup {
    Found(String),
    Missing,
    Failed(String),
}

fn classify_lookup(code: Option<i32>, stdout: &[u8], stderr: &[u8]) -> Lookup {
    if code == Some(1) && stdout.is_empty() && stderr.is_empty() {
        return Lookup::Missing;
    }
    if code == Some(0)
        && let Ok(object) = std::str::from_utf8(stdout)
        && is_object_id(object.trim())
    {
        return Lookup::Found(object.trim().to_owned());
    }
    let error = String::from_utf8_lossy(stderr).trim().to_owned();
    if !error.is_empty() {
        return Lookup::Failed(error);
    }
    Lookup::Failed(format!(
        "Respuesta de búsqueda git inválida (código {code:?})"
    ))
}

fn lookup(directory: &Path, arguments: &[&str]) -> io::Result<Option<String>> {
    let output = command(directory, arguments, &[])?.output()?;
    match classify_lookup(output.status.code(), &output.stdout, &output.stderr) {
        Lookup::Found(object) => Ok(Some(object)),
        Lookup::Missing => Ok(None),
        Lookup::Failed(error) => Err(io::Error::other(error)),
    }
}

pub fn verify_commit(directory: &Path, revision: &str) -> io::Result<Option<String>> {
    if !valid_refname(revision) && !valid_hash_query(revision) && !is_object_id(revision) {
        return Err(io::Error::other("Nombre de revisión git no permitido"));
    }
    let query = format!("{revision}^{{commit}}");
    lookup(directory, &["rev-parse", "--verify", "--quiet", &query])
}

pub fn merge_base(directory: &Path, first: &str, second: &str) -> io::Result<Option<String>> {
    lookup(directory, &["merge-base", first, second])
}

fn permitted_comparison_arguments(arguments: &[&str]) -> bool {
    match arguments {
        [
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--name-status",
            "-z",
            "-M",
            base,
            "--",
        ] => is_object_id(base),
        [
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--name-only",
            "-z",
            old,
            new,
            "--",
        ] => is_object_id(old) && is_object_id(new),
        ["merge-base", base, head] => is_object_id(base) && is_object_id(head),
        ["rev-list", "--count", range] => valid_range(range),
        ["log", "--no-color", "-z", format, maximum, revision]
            if *maximum == menu_commit_limit() =>
        {
            *format == LOG_FORMAT && (is_object_id(revision) || valid_range(revision))
        }
        ["log", "--no-color", "-z", format, "--max-count=1", revision] => {
            *format == LOG_FORMAT && is_object_id(revision)
        }
        ["for-each-ref", format, "refs/heads", "refs/remotes/origin"] => *format == REF_FORMAT,
        _ => false,
    }
}

fn command(
    directory: &Path,
    arguments: &[&str],
    overrides: &[(String, String)],
) -> io::Result<Command> {
    let Some(subcommand) = arguments.first() else {
        return Err(io::Error::other("Subcomando git no permitido"));
    };
    if !ALLOWED_SUBCOMMANDS.contains(subcommand) {
        return Err(io::Error::other(format!(
            "Subcomando git no permitido: {subcommand}"
        )));
    }
    if matches!(
        *subcommand,
        "diff" | "merge-base" | "log" | "rev-list" | "for-each-ref"
    ) && !permitted_comparison_arguments(arguments)
    {
        return Err(io::Error::other("Argumentos git no permitidos"));
    }
    if *subcommand == "worktree" && arguments.get(1) != Some(&"list") {
        return Err(io::Error::other("Solo git worktree list está permitido"));
    }
    if *subcommand == "branch" && arguments != ["branch", "--show-current"] {
        return Err(io::Error::other(
            "Solo git branch --show-current está permitido",
        ));
    }
    if *subcommand == "config" && arguments != FILTER_CONFIG_ARGUMENTS {
        return Err(io::Error::other(
            "Consulta de configuración git no permitida",
        ));
    }
    let mut process = Command::new("git");
    process
        .current_dir(directory)
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.allow=never",
            "-c",
            "submodule.recurse=false",
            "-c",
            "diff.ignoreSubmodules=dirty",
            "-c",
            "log.showSignature=false",
        ])
        .arg(subcommand);
    if matches!(*subcommand, "status" | "diff") {
        // Tracked .gitmodules ignore overrides the config key; only the command-line option overrides it.
        process.arg("--ignore-submodules=dirty");
    }
    process
        .args(&arguments[1..])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    for name in REMOVED_ENVIRONMENT {
        process.env_remove(name);
    }
    for (name, _) in std::env::vars_os() {
        let name_bytes = name.as_encoded_bytes();
        if name_bytes.starts_with(b"GIT_CONFIG_KEY_")
            || name_bytes.starts_with(b"GIT_CONFIG_VALUE_")
        {
            process.env_remove(name);
        }
    }
    process.env("GIT_CONFIG_COUNT", overrides.len().to_string());
    for (index, (key, value)) in overrides.iter().enumerate() {
        process.env(format!("GIT_CONFIG_KEY_{index}"), key);
        process.env(format!("GIT_CONFIG_VALUE_{index}"), value);
    }
    Ok(process)
}

fn output_error(output: &Output) -> io::Error {
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if message.is_empty() {
        return io::Error::other(format!(
            "git terminó con un error (código {})",
            output.status.code().unwrap_or(-1)
        ));
    }
    io::Error::other(message)
}

pub fn run(directory: &Path, arguments: &[&str]) -> io::Result<Vec<u8>> {
    if arguments.first() == Some(&"status") {
        return GitContext::new(directory)?.run(arguments);
    }
    let output = command(directory, arguments, &[])?.output()?;
    if !output.status.success() {
        return Err(output_error(&output));
    }
    Ok(output.stdout)
}

fn head_query(commit: &str, path: &Path) -> Option<Vec<u8>> {
    let bytes = path.as_os_str().as_encoded_bytes();
    if path_has_newline(path) {
        return None;
    }
    let mut query = commit.as_bytes().to_vec();
    query.push(b':');
    query.extend_from_slice(bytes);
    query.push(b'\n');
    Some(query)
}

fn read_bounded(mut reader: impl Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut output = Vec::new();
    let mut buffer = [0; BATCH_READ_BUFFER_BYTES];
    loop {
        let remaining = limit.saturating_sub(output.len() as u64);
        let requested = remaining.saturating_add(1).min(buffer.len() as u64) as usize;
        let count = match reader.read(&mut buffer[..requested]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if count == 0 {
            return Ok(output);
        }
        if count as u64 > remaining {
            return Err(io::Error::new(io::ErrorKind::InvalidData, BATCH_TOO_LARGE));
        }
        output.extend_from_slice(&buffer[..count]);
    }
}

struct BatchChild {
    child: Child,
    input: ChildStdin,
    stdout: ChildStdout,
    stderr: ChildStderr,
}

fn spawn_batch(context: &GitContext, mode: &str) -> io::Result<BatchChild> {
    let mut child = context
        .command(&["cat-file", mode])?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    match pipes {
        (Some(input), Some(stdout), Some(stderr)) => Ok(BatchChild {
            child,
            input,
            stdout,
            stderr,
        }),
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            Err(io::Error::other("git no abrió los pipes del batch"))
        }
    }
}

fn collect_batch(batch: BatchChild, queries: Vec<u8>, limit: Option<u64>) -> io::Result<Output> {
    let BatchChild {
        mut child,
        mut input,
        stdout,
        mut stderr,
    } = batch;
    let writer = std::thread::spawn(move || input.write_all(&queries));
    let error_reader = std::thread::spawn(move || {
        let mut errors = Vec::new();
        stderr.read_to_end(&mut errors)?;
        Ok::<_, io::Error>(errors)
    });
    let output = read_bounded(stdout, limit.unwrap_or(u64::MAX));
    if output.is_err() {
        let _ = child.kill();
    }
    let status = child.wait();
    let written = writer
        .join()
        .map_err(|_| io::Error::other("No se pudieron solicitar los objetos git"))?;
    let stderr = error_reader
        .join()
        .map_err(|_| io::Error::other("No se pudo leer el error de git"))??;
    let stdout = output?;
    let status = status?;
    if status.success() {
        written?;
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn batch_output(
    context: &GitContext,
    mode: &str,
    queries: Vec<u8>,
    limit: Option<u64>,
) -> io::Result<Output> {
    let child = spawn_batch(context, mode)?;
    collect_batch(child, queries, limit)
}

fn blob_size(header: &[u8]) -> io::Result<Option<u64>> {
    if header.ends_with(b" missing") {
        return Ok(None);
    }
    let header = std::str::from_utf8(header).map_err(io::Error::other)?;
    let mut fields = header.split_whitespace();
    let _object = fields.next();
    if fields.next() != Some("blob") {
        return Err(io::Error::other("El objeto git no es un archivo"));
    }
    let bytes = fields
        .next()
        .and_then(|size| size.parse().ok())
        .ok_or_else(|| io::Error::other("Tamaño inválido de objeto git"))?;
    Ok(Some(bytes))
}

fn unreadable(reason: impl Into<String>) -> BlobResult {
    BlobResult::Unreadable {
        reason: reason.into(),
    }
}

fn parse_batch(output: &[u8], paths: &[PathBuf]) -> io::Result<Vec<BlobResult>> {
    let mut remaining = output;
    let mut results = Vec::with_capacity(paths.len());
    for _path in paths {
        let Some(header_end) = remaining.iter().position(|byte| *byte == b'\n') else {
            results.push(unreadable("Respuesta incompleta de git cat-file"));
            continue;
        };
        let header = &remaining[..header_end];
        remaining = &remaining[header_end + 1..];
        let bytes = match blob_size(header) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                results.push(unreadable("El objeto git desapareció"));
                continue;
            }
            Err(error) => {
                results.push(unreadable(error.to_string()));
                remaining = &[];
                continue;
            }
        };
        let Ok(length) = usize::try_from(bytes) else {
            results.push(unreadable("Tamaño inválido de objeto git"));
            remaining = &[];
            continue;
        };
        if length >= remaining.len() || remaining.get(length) != Some(&b'\n') {
            results.push(unreadable("Objeto git incompleto"));
            remaining = &[];
            continue;
        }
        if bytes > MAX_FILE_BYTES {
            results.push(BlobResult::TooLarge { bytes });
        } else {
            results.push(BlobResult::Contents(remaining[..length].to_vec()));
        }
        remaining = &remaining[length + 1..];
    }
    Ok(results)
}

pub(crate) fn missing_blob_result(context: &GitContext, commit: &str, path: &Path) -> BlobResult {
    use std::os::unix::ffi::OsStrExt;
    let Some(mut query) = head_query(commit, path) else {
        return unreadable("La ruta contiene un salto de línea");
    };
    query.pop();
    let output = context
        .command(&["rev-parse"])
        .and_then(|mut process| process.arg(std::ffi::OsStr::from_bytes(&query)).output());
    match output {
        Ok(output) if output.status.success() => {
            unreadable("El objeto git no está disponible localmente")
        }
        Ok(output) if path_is_absent(&output.stderr) => BlobResult::Contents(Vec::new()),
        Ok(output) => unreadable(output_error(&output).to_string()),
        Err(error) => unreadable(error.to_string()),
    }
}

fn path_is_absent(stderr: &[u8]) -> bool {
    let message = String::from_utf8_lossy(stderr);
    message.contains("does not exist in") || message.contains("exists on disk, but not in")
}

#[derive(Debug)]
enum Header {
    Missing,
    TooLarge(u64),
    Blob { object: String, bytes: u64 },
    Invalid(String),
}

fn object_id(header: &[u8]) -> String {
    let object = header
        .split(|byte| *byte == b' ')
        .next()
        .unwrap_or_default();
    String::from_utf8_lossy(object).into_owned()
}

fn batch_reply_bytes(object: &str, bytes: u64) -> u64 {
    // Git replies with `<oid> blob <size>\n`, then the data, then a trailing LF.
    let size_digits = u64::from(bytes.checked_ilog10().unwrap_or(0)) + 1;
    object.len() as u64 + b" blob ".len() as u64 + size_digits + 1 + bytes + 1
}

fn check_headers(context: &GitContext, commit: &str, paths: &[PathBuf]) -> io::Result<Vec<Header>> {
    let mut queries = Vec::new();
    for path in paths {
        if let Some(query) = head_query(commit, path) {
            queries.extend(query);
        }
    }
    if queries.is_empty() {
        return Ok(paths
            .iter()
            .map(|_| Header::Invalid("La ruta contiene un salto de línea".into()))
            .collect());
    }
    let check = batch_output(context, "--batch-check", queries, None)?;
    let mut output_headers = check.stdout.split(|byte| *byte == b'\n');
    let mut headers = Vec::with_capacity(paths.len());
    for path in paths {
        if head_query(commit, path).is_none() {
            headers.push(Header::Invalid("La ruta contiene un salto de línea".into()));
            continue;
        }
        let header = output_headers.next().unwrap_or_default();
        let parsed = match blob_size(header) {
            Ok(None) => Header::Missing,
            Ok(Some(bytes)) if bytes > MAX_FILE_BYTES => Header::TooLarge(bytes),
            Ok(Some(bytes)) => Header::Blob {
                object: object_id(header),
                bytes,
            },
            Err(error) => {
                let reason = if check.status.success() {
                    error.to_string()
                } else {
                    output_error(&check).to_string()
                };
                Header::Invalid(reason)
            }
        };
        headers.push(parsed);
    }
    Ok(headers)
}

fn fetch_blobs(
    context: &GitContext,
    commit: &str,
    paths: &[PathBuf],
    headers: &[Header],
) -> io::Result<Vec<BlobResult>> {
    let mut results: Vec<Option<BlobResult>> = vec![None; paths.len()];
    let mut requested_indices = Vec::new();
    let mut queries = Vec::new();
    let mut expected_bytes = BATCH_SLACK_BYTES;
    for (index, header) in headers.iter().enumerate() {
        match header {
            Header::Missing => {
                results[index] = Some(missing_blob_result(context, commit, &paths[index]))
            }
            Header::TooLarge(bytes) => {
                results[index] = Some(BlobResult::TooLarge { bytes: *bytes })
            }
            Header::Invalid(reason) => results[index] = Some(unreadable(reason.clone())),
            Header::Blob { object, bytes } => {
                expected_bytes += batch_reply_bytes(object, *bytes);
                requested_indices.push(index);
                queries.extend_from_slice(object.as_bytes());
                queries.push(b'\n');
            }
        }
    }
    if !requested_indices.is_empty() {
        let requested_paths: Vec<_> = requested_indices
            .iter()
            .map(|index| paths[*index].clone())
            .collect();
        let blobs = match batch_output(context, "--batch", queries, Some(expected_bytes)) {
            Ok(output) => parse_batch(&output.stdout, &requested_paths)?,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                vec![unreadable(BATCH_TOO_LARGE); requested_indices.len()]
            }
            Err(error) => return Err(error),
        };
        for (index, blob) in requested_indices.into_iter().zip(blobs) {
            results[index] = Some(blob);
        }
    }
    results
        .into_iter()
        .enumerate()
        .map(|(index, result)| {
            result.ok_or_else(|| {
                io::Error::other(format!("Falta el resultado del objeto git {index}"))
            })
        })
        .collect()
}

pub fn batch_groups(sizes: &[u64], budget: u64) -> Vec<Range<usize>> {
    let mut groups = Vec::new();
    let mut start = 0;
    let mut bytes = 0_u64;
    for (index, size) in sizes.iter().enumerate() {
        if index > start && bytes.saturating_add(*size) > budget {
            groups.push(start..index);
            start = index;
            bytes = 0;
        }
        bytes = bytes.saturating_add(*size);
    }
    if start < sizes.len() {
        groups.push(start..sizes.len());
    }
    groups
}

pub fn head_contents(
    context: &GitContext,
    commit: &str,
    paths: &[PathBuf],
    mut consume: impl FnMut(usize, BlobResult) -> io::Result<()>,
) -> io::Result<()> {
    let headers = check_headers(context, commit, paths)?;
    let sizes: Vec<_> = headers
        .iter()
        .map(|header| match header {
            Header::Blob { bytes, .. } => *bytes,
            Header::Missing | Header::TooLarge(_) | Header::Invalid(_) => 0,
        })
        .collect();
    for group in batch_groups(&sizes, BATCH_BYTE_BUDGET) {
        let blobs = fetch_blobs(
            context,
            commit,
            &paths[group.clone()],
            &headers[group.clone()],
        )?;
        for (offset, blob) in blobs.into_iter().enumerate() {
            consume(group.start + offset, blob)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/common/mod.rs"]
pub(crate) mod fixtures;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_entries_without_driver_are_skipped() {
        assert_eq!(
            parse_filter_drivers(b"filter.foo\0filter..clean\0filter.a.clean\0").unwrap(),
            ["a"]
        );
        assert!(parse_filter_drivers(b"filter.a.\0").is_err());
        assert!(parse_filter_drivers(b"filter.\xff.clean\0").is_err());
    }

    #[test]
    fn oversized_batch_reply_is_cut_off() {
        let mut reader = std::io::Cursor::new(vec![b'x'; 1024]);
        let error = read_bounded(&mut reader, 10).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "Respuesta de git mayor de lo esperado");
        assert_eq!(reader.position(), 11);
    }

    #[test]
    fn bounded_reply_accepts_exact_limit_and_empty_output() {
        assert_eq!(read_bounded(&b"abc"[..], 3).unwrap(), b"abc");
        assert_eq!(read_bounded(&b""[..], 0).unwrap(), b"");
    }

    #[test]
    fn baseline_is_pinned_to_one_commit() {
        let directory = super::fixtures::repository();
        let context = GitContext::new(directory.path()).unwrap();
        let paths = vec![PathBuf::from("file.txt")];
        let commit =
            String::from_utf8(context.run(&["rev-parse", "HEAD^{commit}"]).unwrap()).unwrap();
        let headers = check_headers(&context, commit.trim(), &paths).unwrap();
        super::fixtures::commit_file(
            directory.path(),
            "file.txt",
            b"new baseline with more bytes\n",
            "move HEAD",
        );
        let blobs = fetch_blobs(&context, commit.trim(), &paths, &headers).unwrap();
        assert_eq!(blobs, vec![BlobResult::Contents(b"old\n".to_vec())]);
    }

    #[test]
    fn missing_blob_result_uses_pinned_commit() {
        let directory = super::fixtures::repository();
        let context = GitContext::new(directory.path()).unwrap();
        let commit =
            String::from_utf8(context.run(&["rev-parse", "HEAD^{commit}"]).unwrap()).unwrap();
        super::fixtures::commit_file(directory.path(), "later.txt", b"new file\n", "move HEAD");
        assert_eq!(
            missing_blob_result(&context, commit.trim(), Path::new("later.txt")),
            BlobResult::Contents(Vec::new())
        );
    }

    #[test]
    fn filter_driver_names_parse_dotted_names() {
        assert_eq!(
            parse_filter_drivers(
                b"filter.a.clean\0filter.lfs.process\0filter.x.y.smudge\0filter.a.smudge\0"
            )
            .unwrap(),
            ["a", "lfs", "x.y"]
        );
    }

    #[test]
    fn missing_head_path_is_empty_content() {
        let directory = tempfile::tempdir().unwrap();
        for arguments in [
            vec!["init", "-q"],
            vec![
                "-c",
                "user.name=Astreo Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-qm",
                "initial",
            ],
        ] {
            let output = Command::new("git")
                .arg("-C")
                .arg(directory.path())
                .args(arguments)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_SYSTEM", "/dev/null")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let context = GitContext::new(directory.path()).unwrap();
        let commit =
            String::from_utf8(context.run(&["rev-parse", "HEAD^{commit}"]).unwrap()).unwrap();
        assert_eq!(
            missing_blob_result(&context, commit.trim(), Path::new("nope.rs")),
            BlobResult::Contents(vec![])
        );
    }

    #[test]
    fn head_blobs_fetched_in_budgeted_groups() {
        const MEGABYTE: u64 = 1024 * 1024;
        let sizes = [40 * MEGABYTE, 30 * MEGABYTE, 50 * MEGABYTE, 10 * MEGABYTE];
        assert_eq!(batch_groups(&sizes, 64 * MEGABYTE), vec![0..1, 1..2, 2..4]);
    }

    #[test]
    fn vanished_object_is_unreadable_not_added() {
        let paths = vec![PathBuf::from("vanished")];
        let results = parse_batch(b"HEAD:vanished missing\n", &paths).unwrap();
        assert_eq!(results, vec![unreadable("El objeto git desapareció")]);
    }

    #[test]
    fn batch_preserves_binary_bytes_and_missing_paths() {
        let paths = vec![PathBuf::from("a b"), PathBuf::from("missing")];
        let results = parse_batch(b"abc blob 3\na\0b\nHEAD:missing missing\n", &paths).unwrap();
        assert_eq!(
            results,
            vec![
                BlobResult::Contents(b"a\0b".to_vec()),
                unreadable("El objeto git desapareció")
            ]
        );
    }

    #[test]
    fn malformed_later_blob_keeps_completed_blobs() {
        let paths = vec![PathBuf::from("first"), PathBuf::from("second")];
        let results = parse_batch(b"abc blob 2\nok\ndef malformed\n", &paths).unwrap();
        assert_eq!(results[0], BlobResult::Contents(b"ok".to_vec()));
        assert!(matches!(results[1], BlobResult::Unreadable { .. }));
    }

    #[test]
    fn partial_batch_keeps_completed_blobs() {
        let paths = vec![
            PathBuf::from("first"),
            PathBuf::from("second"),
            PathBuf::from("third"),
        ];
        let results = parse_batch(b"abc blob 2\nok\ndef blob 4\nx", &paths).unwrap();
        assert_eq!(results[0], BlobResult::Contents(b"ok".to_vec()));
        assert!(matches!(results[1], BlobResult::Unreadable { .. }));
        assert!(matches!(results[2], BlobResult::Unreadable { .. }));
    }
}

#[cfg(test)]
mod lookup_tests {
    use super::*;

    #[test]
    fn lookup_classification_table() {
        let oid = "a".repeat(40);
        for (code, stdout, stderr, expected) in [
            (Some(1), "", "", Lookup::Missing),
            (Some(0), oid.as_str(), "", Lookup::Found(oid.clone())),
            (
                Some(0),
                oid.as_str(),
                "warning: lookup warning",
                Lookup::Found(oid.clone()),
            ),
            (
                Some(128),
                "",
                "fatal: unavailable",
                Lookup::Failed("fatal: unavailable".into()),
            ),
            (
                None,
                "",
                "interrupted",
                Lookup::Failed("interrupted".into()),
            ),
            (
                Some(1),
                "",
                "fatal: unavailable",
                Lookup::Failed("fatal: unavailable".into()),
            ),
        ] {
            assert_eq!(
                classify_lookup(code, stdout.as_bytes(), stderr.as_bytes()),
                expected
            );
        }
        assert!(matches!(
            classify_lookup(Some(0), b"bad oid", b""),
            Lookup::Failed(_)
        ));
        assert!(matches!(
            classify_lookup(Some(1), oid.as_bytes(), b""),
            Lookup::Failed(_)
        ));
    }
}
