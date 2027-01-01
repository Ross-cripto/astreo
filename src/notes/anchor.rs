use super::{Anchor, Note, NoteState};
use crate::review::model::ReviewSet;
use crate::review::{
    diff::LineKind,
    model::{CodeLine, TextBody},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolved {
    File,
    Line {
        index: usize,
        number: usize,
        lost: bool,
    },
}

pub fn resolve(anchor: &Anchor, lines: &[CodeLine]) -> Resolved {
    let Anchor::Line { number, text } = anchor else {
        return Resolved::File;
    };
    if lines.is_empty() {
        return Resolved::File;
    }
    let matching = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.text.trim_end() == text.trim_end())
        .min_by_key(|(_, line)| (line.number.abs_diff(*number), line.number));
    if let Some((index, line)) = matching {
        return Resolved::Line {
            index,
            number: line.number,
            lost: false,
        };
    }
    let index = number.saturating_sub(1).min(lines.len() - 1);
    Resolved::Line {
        index,
        number: lines[index].number,
        lost: true,
    }
}

pub fn composer_anchor(text: &TextBody, section: usize) -> Option<Anchor> {
    let section = text.sections.get(section)?;
    let lines = text.lines.get(section.range.clone())?;
    let line = lines
        .iter()
        .rev()
        .find(|line| line.kind != LineKind::Context)
        .or_else(|| lines.last())?;
    Some(Anchor::Line {
        number: line.number,
        text: line.text.clone(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NoteOrderKey {
    file_index: usize,
    path: std::path::PathBuf,
    number: usize,
    created_at: u64,
    id: u64,
}

pub fn resolve_detached(anchor: &Anchor) -> Resolved {
    match anchor {
        Anchor::File => Resolved::File,
        Anchor::Line { number, .. } => Resolved::Line {
            index: number.saturating_sub(1),
            number: *number,
            lost: false,
        },
    }
}

pub fn ordering_key(review: &ReviewSet, note: &Note) -> NoteOrderKey {
    let file = review
        .files
        .iter()
        .enumerate()
        .find(|(_, file)| file.path == note.path);
    let resolved = match file {
        Some((_, file)) => resolve(
            &note.anchor,
            file.text().map_or(&[], |text| text.lines.as_slice()),
        ),
        None => resolve_detached(&note.anchor),
    };
    let number = match resolved {
        Resolved::File => 0,
        Resolved::Line { number, .. } => number,
    };
    NoteOrderKey {
        file_index: file.map_or(usize::MAX, |(index, _)| index),
        path: note.path.clone(),
        number,
        created_at: note.created_at,
        id: note.id,
    }
}

pub fn ordered_notes<'a>(review: &ReviewSet, notes: &'a [Note]) -> Vec<&'a Note> {
    let mut ordered: Vec<_> = notes.iter().collect();
    ordered.sort_by_cached_key(|note| ordering_key(review, note));
    ordered
}

pub fn navigation(
    review: &ReviewSet,
    notes: &[Note],
    current: Option<u64>,
    forward: bool,
) -> Option<u64> {
    navigation_from_position(review, notes, current, None, forward)
}

pub fn navigation_from_position(
    review: &ReviewSet,
    notes: &[Note],
    current: Option<u64>,
    previous_position: Option<&NoteOrderKey>,
    forward: bool,
) -> Option<u64> {
    let mut ordered = Vec::new();
    let mut position = previous_position.cloned();
    for note in notes {
        let key = ordering_key(review, note);
        if current == Some(note.id) {
            position = Some(key.clone());
        }
        if note.state == NoteState::Open && key.file_index != usize::MAX {
            ordered.push((key, note.id));
        }
    }
    ordered.sort_by(|(left, _), (right, _)| left.cmp(right));
    if forward {
        ordered
            .iter()
            .find(|(key, _)| position.as_ref().is_none_or(|position| key > position))
            .or_else(|| ordered.first())
            .map(|(_, id)| *id)
    } else {
        ordered
            .iter()
            .rev()
            .find(|(key, _)| position.as_ref().is_none_or(|position| key < position))
            .or_else(|| ordered.last())
            .map(|(_, id)| *id)
    }
}
