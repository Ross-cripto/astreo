use super::model::Stats;
use similar::{Algorithm, DiffOp, DiffTag, TextDiff};
use std::ops::Range;

pub const PAIR_SIMILARITY: f32 = 0.5;
pub const MAX_PAIRING_CHARS: usize = 2000;
pub const LINE_DIFF_ALGORITHM: Algorithm = Algorithm::Patience;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Modified,
}

#[derive(Clone, Debug)]
pub struct GhostLine {
    pub number: usize,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct GhostFragment {
    pub start: usize,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct DiffLine {
    pub number: usize,
    pub old_number: Option<usize>,
    pub text: String,
    pub kind: LineKind,
    pub ghosts: Vec<GhostLine>,
    pub ghost_fragment: Option<GhostFragment>,
    pub word_ranges: Vec<Range<usize>>,
}

/// Ghost anchors use new-line indices; trailing deletions have no new-line anchor.
#[derive(Clone, Debug, Default)]
pub struct FileDiff {
    pub lines: Vec<DiffLine>,
    pub trailing_ghosts: Vec<GhostLine>,
    pub added: usize,
    pub removed: usize,
}

fn line_offsets(bytes: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let mut offset = 0;
    std::iter::from_fn(move || {
        if offset >= bytes.len() {
            return None;
        }
        let start = offset;
        while offset < bytes.len() && !matches!(bytes[offset], b'\r' | b'\n') {
            offset += 1;
        }
        if bytes.get(offset) == Some(&b'\r') && bytes.get(offset + 1) == Some(&b'\n') {
            offset += 2;
        } else if offset < bytes.len() {
            offset += 1;
        }
        Some(start)
    })
}

pub fn line_starts(text: &str) -> Vec<usize> {
    line_offsets(text.as_bytes()).collect()
}

pub fn count_lines(bytes: &[u8]) -> usize {
    line_offsets(bytes).count()
}

pub fn line_text(text: &str) -> &str {
    text.strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .or_else(|| text.strip_suffix('\r'))
        .unwrap_or(text)
}

pub fn count_changed_lines(old: &str, new: &str) -> Stats {
    let old_starts = line_starts(old);
    let new_starts = line_starts(new);
    let old_lines = source_lines(old, &old_starts);
    let new_lines = source_lines(new, &new_starts);
    let diff = TextDiff::configure()
        .algorithm(LINE_DIFF_ALGORITHM)
        .diff_slices(&old_lines, &new_lines);
    stats_from_ops(diff.ops())
}

fn stats_from_ops(ops: &[DiffOp]) -> Stats {
    let mut stats = Stats::default();
    for operation in ops {
        let (tag, old_range, new_range) = operation.as_tag_tuple();
        if tag != DiffTag::Equal {
            stats.added += new_range.len();
            stats.removed += old_range.len();
        }
    }
    stats
}

fn pairing_ratio(old: &str, new: &str) -> f32 {
    if old.chars().count() > MAX_PAIRING_CHARS || new.chars().count() > MAX_PAIRING_CHARS {
        return 0.0;
    }
    TextDiff::from_chars(old.trim(), new.trim()).ratio()
}

fn pair_fragment(old: &str, new: &str, start: usize) -> Option<GhostFragment> {
    let old_changed_bytes = changed_range(old, new);
    let text = &old[old_changed_bytes];
    if text.trim().is_empty() {
        return None;
    }
    Some(GhostFragment {
        start,
        text: text.to_owned(),
    })
}

pub fn diff_lines(old: &str, new: &str) -> FileDiff {
    let old_starts = line_starts(old);
    let new_starts = line_starts(new);
    let old_lines = source_lines(old, &old_starts);
    let new_lines = source_lines(new, &new_starts);
    let diff = TextDiff::configure()
        .algorithm(LINE_DIFF_ALGORITHM)
        .diff_slices(&old_lines, &new_lines);
    let stats = stats_from_ops(diff.ops());
    let mut result = FileDiff {
        added: stats.added,
        removed: stats.removed,
        ..FileDiff::default()
    };
    let mut pending_ghosts = Vec::new();
    for operation in diff.ops() {
        let (tag, old_range, new_range) = operation.as_tag_tuple();
        if tag == DiffTag::Equal {
            for (old_index, new_index) in old_range.zip(new_range) {
                result.lines.push(DiffLine {
                    number: new_index + 1,
                    old_number: Some(old_index + 1),
                    text: line_text(new_lines[new_index]).to_owned(),
                    kind: LineKind::Context,
                    ghosts: std::mem::take(&mut pending_ghosts),
                    ghost_fragment: None,
                    word_ranges: Vec::new(),
                });
            }
            continue;
        }
        let mut old_indices = old_range;
        let mut pairing_allowed = true;
        for new_index in new_range {
            let new_text = line_text(new_lines[new_index]);
            let counterpart = old_indices.next();
            let paired = counterpart.filter(|old_index| {
                pairing_allowed
                    && pairing_ratio(line_text(old_lines[*old_index]), new_text) >= PAIR_SIMILARITY
            });
            pairing_allowed = paired.is_some();
            let (kind, ghost_fragment, word_ranges) = if let Some(old_index) = paired {
                let old_text = line_text(old_lines[old_index]);
                let new_changed_bytes = changed_range(new_text, old_text);
                let fragment = pair_fragment(old_text, new_text, new_changed_bytes.start);
                (LineKind::Modified, fragment, vec![new_changed_bytes])
            } else {
                if let Some(old_index) = counterpart {
                    pending_ghosts.push(ghost_line(old_index, &old_lines));
                }
                (LineKind::Added, None, Vec::new())
            };
            result.lines.push(DiffLine {
                number: new_index + 1,
                old_number: paired.map(|index| index + 1),
                text: new_text.to_owned(),
                kind,
                ghosts: std::mem::take(&mut pending_ghosts),
                ghost_fragment,
                word_ranges,
            });
        }
        for old_index in old_indices {
            pending_ghosts.push(ghost_line(old_index, &old_lines));
        }
    }
    result.trailing_ghosts = pending_ghosts;
    normalize_equal_anchors(&mut result.lines, &new_lines);
    result
}

fn normalize_equal_anchors(lines: &mut [DiffLine], source_lines: &[&str]) {
    let mut first_candidate = 0;
    for index in 0..lines.len() {
        if lines[index].kind != LineKind::Context {
            if lines[index].old_number.is_some() || !lines[index].ghosts.is_empty() {
                first_candidate = index + 1;
            }
            continue;
        }
        if !lines[index].ghosts.is_empty() {
            first_candidate = index + 1;
            continue;
        }
        let earlier_equal = (first_candidate..index).find(|candidate| {
            lines[*candidate].kind == LineKind::Added
                && source_lines[*candidate] == source_lines[index]
        });
        if let Some(earlier_equal) = earlier_equal {
            lines[earlier_equal].kind = LineKind::Context;
            lines[earlier_equal].old_number = lines[index].old_number;
            lines[index].kind = LineKind::Added;
            lines[index].old_number = None;
            first_candidate = earlier_equal + 1;
        } else {
            first_candidate = index + 1;
        }
    }
}

fn source_lines<'a>(source: &'a str, starts: &[usize]) -> Vec<&'a str> {
    starts
        .iter()
        .enumerate()
        .map(|(index, start)| {
            &source[*start..starts.get(index + 1).copied().unwrap_or(source.len())]
        })
        .collect()
}

fn ghost_line(index: usize, lines: &[&str]) -> GhostLine {
    GhostLine {
        number: index + 1,
        text: line_text(lines[index]).to_owned(),
    }
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn changed_range(text: &str, other: &str) -> Range<usize> {
    let mut start = 0;
    for (character, other_character) in text.chars().zip(other.chars()) {
        if character != other_character {
            break;
        }
        start += character.len_utf8();
    }
    let mut end = text.len();
    let mut other_end = other.len();
    while end > start && other_end > start {
        let Some(character) = text[..end].chars().next_back() else {
            break;
        };
        let Some(other_character) = other[..other_end].chars().next_back() else {
            break;
        };
        if character != other_character {
            break;
        }
        end -= character.len_utf8();
        other_end -= other_character.len_utf8();
    }
    if start < end && text[start..end].trim().is_empty() {
        return start..end;
    }
    if start == end && !text[..start].chars().next_back().is_some_and(is_word) {
        return start..end;
    }
    while let Some(character) = text[..start].chars().next_back() {
        if !is_word(character) {
            break;
        }
        start -= character.len_utf8();
    }
    while let Some(character) = text[end..].chars().next() {
        if !is_word(character) {
            break;
        }
        end += character.len_utf8();
    }
    let mut depth: usize = 0;
    for (offset, character) in text[start..].char_indices() {
        if character == '(' {
            depth += 1;
        }
        if character == ')' {
            depth = depth.saturating_sub(1);
            if depth == 0 && start + offset >= end {
                end = start + offset + 1;
                break;
            }
        }
        if start + offset >= end && depth == 0 {
            break;
        }
    }
    start..end
}
