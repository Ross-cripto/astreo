use super::{
    Anchor, Note, NoteState,
    anchor::{self, Resolved},
};
use crate::review::model::ReviewSet;
use std::path::PathBuf;

const MIN_FENCE_LENGTH: usize = 3;
pub const REVIEW_TITLE: &str = "# Notas de revisión";
pub const REVIEW_MARKER: &str =
    "Astreo mantiene este archivo al día; lo que cambies aquí se sobrescribe.";
pub fn is_astreo_review(bytes: &[u8]) -> bool {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        // A bounded read can stop inside a multibyte character; that alone is not foreign.
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return false,
    };
    text.lines().next() == Some(REVIEW_TITLE)
        && text.lines().take(5).any(|line| line == REVIEW_MARKER)
}

#[derive(Clone, Debug)]
pub struct ExportNote {
    pub path: PathBuf,
    pub number: Option<usize>,
    pub lost: bool,
    pub snippet: Option<String>,
    pub body: String,
}

pub use super::anchor::{navigation, ordered_notes};
pub fn resolved_note(review: &ReviewSet, note: &Note) -> ExportNote {
    let resolved = review
        .files
        .iter()
        .find(|file| file.path == note.path)
        .map(|file| {
            anchor::resolve(
                &note.anchor,
                file.text().map_or(&[], |text| text.lines.as_slice()),
            )
        });
    let (number, lost) = match resolved {
        Some(Resolved::Line { number, lost, .. }) => (Some(number), lost),
        Some(Resolved::File) => (None, false),
        None => match &note.anchor {
            Anchor::File => (None, false),
            Anchor::Line { number, .. } => (Some(*number), false),
        },
    };
    let snippet = match &note.anchor {
        Anchor::Line { text, .. } if number.is_some() => Some(text.clone()),
        _ => None,
    };
    ExportNote {
        path: note.path.clone(),
        number,
        lost,
        snippet,
        body: note.body.clone(),
    }
}
pub fn export_notes(review: &ReviewSet, notes: &[Note]) -> Vec<ExportNote> {
    ordered_notes(review, notes)
        .into_iter()
        .filter(|note| note.state == NoteState::Open)
        .map(|note| resolved_note(review, note))
        .collect()
}
fn blocks(notes: &[ExportNote]) -> String {
    notes.iter().map(single_note).collect::<Vec<_>>().join("\n")
}
fn plural(count: usize) -> &'static str {
    if count == 1 { "nota" } else { "notas" }
}
pub fn review_markdown(branch: &str, notes: &[ExportNote]) -> Option<String> {
    if notes.is_empty() {
        return None;
    }
    let branch = code_span(branch);
    Some(format!(
        "{REVIEW_TITLE}\n\nRama {branch} · {} {}\n{REVIEW_MARKER}\n\n{}",
        notes.len(),
        plural(notes.len()),
        blocks(notes)
    ))
}
pub fn saved_markdown(branch: &str, notes: &[ExportNote]) -> Option<String> {
    review_markdown(branch, notes).map(|text| text.replacen(&format!("{REVIEW_MARKER}\n"), "", 1))
}
pub fn prompt(branch: &str, notes: &[ExportNote]) -> String {
    let instructions = if notes.len() == 1 {
        "Dice el archivo y la línea, con el código que había cuando la escribí. Atiéndela."
    } else {
        "Cada una dice el archivo y la línea, con el código que había cuando la escribí. Atiéndelas una a una."
    };
    let branch = code_span(branch);
    format!(
        "Revisé tus cambios en {branch} y te dejo {} {}. {instructions}\n\n{}",
        notes.len(),
        plural(notes.len()),
        blocks(notes)
    )
}
pub fn single_note(note: &ExportNote) -> String {
    let location = note
        .number
        .map(|number| format!("línea {number}"))
        .unwrap_or_else(|| "archivo".into());
    let changed = if note.lost {
        " (la línea cambió)"
    } else {
        ""
    };
    let path = sanitize_controls(&note.path.to_string_lossy());
    let mut block = format!("## {path} · {location}{changed}\n\n");
    if let Some(snippet) = &note.snippet {
        let fence = backtick_fence(snippet, MIN_FENCE_LENGTH);
        let extension = note
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .filter(|extension| valid_extension(extension))
            .unwrap_or("");
        block.push_str(&format!("{fence}{extension}\n{snippet}\n{fence}\n\n"));
    }
    block.push_str(note.body.trim_end());
    block.push('\n');
    block
}

fn sanitize_controls(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                '\u{FFFD}'
            } else {
                character
            }
        })
        .collect()
}

fn valid_extension(extension: &str) -> bool {
    const MAX_EXTENSION_LENGTH: usize = 16;
    !extension.is_empty()
        && extension.len() <= MAX_EXTENSION_LENGTH
        && extension
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+' | b'-'))
}

fn code_span(text: &str) -> String {
    let text = sanitize_controls(text);
    let fence = backtick_fence(&text, 1);
    let needs_padding = code_span_needs_padding(&text);
    if needs_padding {
        format!("{fence} {text} {fence}")
    } else {
        format!("{fence}{text}{fence}")
    }
}

fn backtick_fence(text: &str, minimum: usize) -> String {
    let longest = text
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    "`".repeat((longest + 1).max(minimum))
}

fn code_span_needs_padding(text: &str) -> bool {
    if text.starts_with('`') || text.ends_with('`') {
        return true;
    }
    if !text.starts_with(' ') || !text.ends_with(' ') {
        return false;
    }
    text.chars().any(|character| character != ' ')
}
