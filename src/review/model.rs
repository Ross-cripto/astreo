use super::{
    diff::{self, FileDiff, GhostFragment, LineKind},
    sections::{self, Section},
    syntax::{self, SyntaxSpan, SyntaxToken},
};
use crate::seen::ContentIdentity;
use crate::workspace::{excessive_line_count, status::ChangeKind};
use std::sync::Arc;
use std::{io, ops::Range, path::PathBuf, time::SystemTime};

const BINARY_PROBE_BYTES: usize = 8192;
pub const CHANGED_LINES_PER_MINUTE: usize = 80;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub added: usize,
    pub removed: usize,
}

/// File order is also the order used by reading navigation and the sidebar.
#[derive(Clone, Debug)]
pub struct ReviewSet {
    pub worktree: PathBuf,
    pub repository: PathBuf,
    pub branch: String,
    pub head_commit: Option<String>,
    pub comparison: crate::workspace::compare::ResolvedComparison,
    pub files: Vec<ReviewFile>,
    pub last_change: Option<SystemTime>,
    pub notice: Option<String>,
}

impl ReviewSet {
    pub fn stats(&self) -> Stats {
        let mut stats = Stats::default();
        for file in &self.files {
            stats.added += file.stats.added;
            stats.removed += file.stats.removed;
        }
        stats
    }

    pub fn section_destination(
        &self,
        file: usize,
        section: usize,
        forward: bool,
    ) -> Option<(usize, usize)> {
        let count = self
            .files
            .get(file)?
            .text()
            .map_or(0, |body| body.sections.len());
        self.section_destination_with_count(file, section, forward, count)
    }

    pub fn section_destination_with_count(
        &self,
        file: usize,
        section: usize,
        forward: bool,
        count: usize,
    ) -> Option<(usize, usize)> {
        self.files.get(file)?;
        if forward {
            if section + 1 < count {
                return Some((file, section + 1));
            }
            if file + 1 < self.files.len() {
                return Some((file + 1, 0));
            }
        } else {
            if section > 0 {
                return Some((file, section - 1));
            }
            if file > 0 {
                return Some((
                    file - 1,
                    self.files[file - 1]
                        .text()
                        .map_or(0, |body| body.sections.len().saturating_sub(1)),
                ));
            }
        }
        None
    }

    pub fn minutes(&self) -> usize {
        let stats = self.stats();
        (stats.added + stats.removed).div_ceil(CHANGED_LINES_PER_MINUTE)
    }

    pub fn section_count(&self) -> usize {
        self.files
            .iter()
            .filter_map(ReviewFile::text)
            .map(|body| body.sections.len())
            .sum()
    }
}

#[derive(Clone, Debug)]
pub struct TextSegment {
    pub range: Range<usize>,
    pub token: SyntaxToken,
    pub word_highlight: bool,
}

#[derive(Clone, Debug)]
pub struct CodeLine {
    pub number: usize,
    pub old_number: Option<usize>,
    pub text: String,
    pub kind: LineKind,
    pub segments: Vec<TextSegment>,
    pub ghost_fragment: Option<GhostFragment>,
}

#[derive(Clone, Debug)]
pub struct OldLine {
    pub indent_bytes: usize,
    pub number: usize,
    pub text: String,
    pub segments: Vec<TextSegment>,
    pub removed: bool,
}

/// Rows borrow file data through indices, including expanded and previous-version rows.
#[derive(Clone, Debug)]
pub enum Row {
    SectionHeader(usize),
    Ghost(usize),
    GhostFragment(usize),
    Line(usize),
    OldLine(usize),
    Fold { range: Range<usize> },
    FileFooter,
    Note(u64),
    Composer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoColorsReason {
    OverOneMegabyte,
    HighlightFailed,
}

impl NoColorsReason {
    pub fn caption(self) -> &'static str {
        match self {
            Self::OverOneMegabyte => "Sin colores · más de 1 MB",
            Self::HighlightFailed => "Sin colores · resaltado no disponible",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TextBody {
    pub lines: Vec<CodeLine>,
    pub old_lines: Vec<OldLine>,
    pub sections: Vec<Section>,
    pub rows: Vec<Row>,
    pub no_colors_reason: Option<NoColorsReason>,
    pub longest_line_columns: usize,
    pub sections_by_changes: bool,
}

/// Placeholder variants prevent failed or unsafe reads from masquerading as empty text.
#[derive(Clone, Debug)]
pub enum FileBody {
    Text(Arc<TextBody>),
    Binary,
    TooLarge { bytes: u64 },
    TooLong { lines: usize },
    Special,
    Unreadable { reason: String },
}

/// Text analysis is immutable after loading so rendering only indexes cached data.
#[derive(Clone, Debug)]
pub struct ReviewFile {
    pub identity: ContentIdentity,
    pub base_identity: ContentIdentity,
    pub content: Option<Arc<[u8]>>,
    pub path: PathBuf,
    pub status: ChangeKind,
    pub stats: Stats,
    pub body: FileBody,
}

impl ReviewFile {
    pub fn placeholder(path: PathBuf, status: ChangeKind, body: FileBody) -> Self {
        let identity = match &body {
            FileBody::Unreadable { reason } => ContentIdentity::of(reason.as_bytes()),
            FileBody::Special => ContentIdentity::of(b"Archivo especial"),
            _ => ContentIdentity::of(b""),
        };
        Self {
            identity,
            base_identity: ContentIdentity::of(b""),
            content: None,
            path,
            status,
            stats: Stats::default(),
            body,
        }
    }

    pub fn text(&self) -> Option<&TextBody> {
        match &self.body {
            FileBody::Text(body) => Some(body),
            _ => None,
        }
    }
}

pub fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_PROBE_BYTES)].contains(&0)
}

pub fn build_file(
    path: PathBuf,
    status: ChangeKind,
    old: Vec<u8>,
    new: Vec<u8>,
) -> io::Result<ReviewFile> {
    let identity = ContentIdentity::of(&new);
    let base_identity = ContentIdentity::of(&old);
    if is_binary(&old) || is_binary(&new) {
        let mut file = ReviewFile::placeholder(path, status, FileBody::Binary);
        file.identity = identity;
        file.base_identity = base_identity;
        return Ok(file);
    }
    if let Some(lines) = excessive_line_count(&old, &new) {
        let mut file = ReviewFile::placeholder(path, status, FileBody::TooLong { lines });
        file.base_identity = base_identity;
        return Ok(file);
    }
    let content: Arc<[u8]> = new.clone().into();
    let old = String::from_utf8_lossy(&old);
    let new = String::from_utf8_lossy(&new);
    let diff = diff::diff_lines(&old, &new);
    let analysis = analyze_text(&path, &old, &new, &diff);
    let lines = code_lines(&new, &analysis.new_spans, &diff);
    debug_assert_eq!(lines.len(), diff.lines.len());
    let old_lines = old_code_lines(&old, &analysis.old_spans, &diff);
    let mut sections = analysis.sections;
    let rows = if status == ChangeKind::Deleted || (lines.is_empty() && !old_lines.is_empty()) {
        build_deleted_rows(&old_lines, &mut sections)
    } else {
        build_text_rows(&diff, &sections)
    };
    let longest_line_columns = longest_line_columns(&lines, &old_lines);
    Ok(ReviewFile {
        identity,
        base_identity,
        content: Some(content),
        path,
        status,
        stats: Stats {
            added: diff.added,
            removed: diff.removed,
        },
        body: FileBody::Text(Arc::new(TextBody {
            lines,
            old_lines,
            sections,
            rows,
            no_colors_reason: analysis.no_colors_reason,
            longest_line_columns,
            sections_by_changes: analysis.sections_by_changes,
        })),
    })
}

struct TextAnalysis {
    new_spans: Vec<SyntaxSpan>,
    old_spans: Vec<SyntaxSpan>,
    sections: Vec<Section>,
    no_colors_reason: Option<NoColorsReason>,
    sections_by_changes: bool,
}

fn highlight_and_section(
    path: &std::path::Path,
    old: &str,
    new: &str,
    diff: &FileDiff,
) -> io::Result<TextAnalysis> {
    Ok(TextAnalysis {
        new_spans: syntax::highlight(path, new)?,
        old_spans: syntax::highlight(path, old)?,
        sections: sections::sections_for(path, new, diff)?,
        no_colors_reason: None,
        sections_by_changes: false,
    })
}

fn analyze_text(path: &std::path::Path, old: &str, new: &str, diff: &FileDiff) -> TextAnalysis {
    if old.len().max(new.len()) > syntax::HIGHLIGHT_LIMIT {
        let (sections, sections_by_changes) = match sections::sections_for(path, new, diff) {
            Ok(sections) => (sections, false),
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                (sections::hunk_sections(diff), true)
            }
        };
        return TextAnalysis {
            new_spans: Vec::new(),
            old_spans: Vec::new(),
            sections,
            no_colors_reason: Some(NoColorsReason::OverOneMegabyte),
            sections_by_changes,
        };
    }
    match highlight_and_section(path, old, new, diff) {
        Ok(analysis) => analysis,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            TextAnalysis {
                new_spans: Vec::new(),
                old_spans: Vec::new(),
                sections: sections::hunk_sections(diff),
                no_colors_reason: Some(NoColorsReason::HighlightFailed),
                sections_by_changes: false,
            }
        }
    }
}

fn code_lines(source: &str, spans: &[SyntaxSpan], diff: &FileDiff) -> Vec<CodeLine> {
    let starts = diff::line_starts(source);
    let mut lines = Vec::with_capacity(starts.len());
    for (index, start) in starts.iter().copied().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(source.len());
        let text = diff::line_text(&source[start..end]);
        let change = &diff.lines[index];
        lines.push(CodeLine {
            number: index + 1,
            old_number: change.old_number,
            text: text.to_owned(),
            kind: change.kind,
            segments: text_segments(
                text,
                &syntax::line_spans(spans, start..start + text.len()),
                &change.word_ranges,
            ),
            ghost_fragment: change.ghost_fragment.clone(),
        });
    }
    lines
}

fn old_code_lines(source: &str, spans: &[SyntaxSpan], diff: &FileDiff) -> Vec<OldLine> {
    let starts = diff::line_starts(source);
    let mut lines = Vec::with_capacity(starts.len());
    for (index, start) in starts.iter().copied().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(source.len());
        let text = diff::line_text(&source[start..end]);
        lines.push(OldLine {
            indent_bytes: text.len() - text.trim_start().len(),
            number: index + 1,
            text: text.to_owned(),
            segments: text_segments(
                text,
                &syntax::line_spans(spans, start..start + text.len()),
                &[],
            ),
            removed: true,
        });
    }
    for line in &diff.lines {
        if line.kind == LineKind::Context
            && let Some(old_number) = line.old_number
            && let Some(old_line) = lines.get_mut(old_number - 1)
        {
            old_line.removed = false;
        }
    }
    lines
}

fn text_segments(text: &str, spans: &[SyntaxSpan], words: &[Range<usize>]) -> Vec<TextSegment> {
    let mut boundaries = vec![0, text.len()];
    for span in spans {
        boundaries.extend([span.range.start, span.range.end]);
    }
    for word in words {
        boundaries.extend([word.start, word.end]);
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut span_index = 0;
    let mut word_index = 0;
    let mut segments = Vec::new();
    for boundary in boundaries.windows(2) {
        let range = boundary[0]..boundary[1];
        while span_index < spans.len() && spans[span_index].range.end <= range.start {
            span_index += 1;
        }
        while word_index < words.len() && words[word_index].end <= range.start {
            word_index += 1;
        }
        let token = spans
            .get(span_index)
            .filter(|span| span.range.contains(&range.start))
            .map(|span| span.token)
            .unwrap_or(SyntaxToken::Code);
        let word_highlight = words
            .get(word_index)
            .is_some_and(|word| word.contains(&range.start));
        segments.push(TextSegment {
            range,
            token,
            word_highlight,
        });
    }
    segments
}

fn build_deleted_rows(old_lines: &[OldLine], sections: &mut Vec<Section>) -> Vec<Row> {
    sections.clear();
    sections.push(Section {
        title: "Eliminado".into(),
        caption: sections::range_label(&(0..old_lines.len()), true),
        range: 0..0,
        is_new: false,
    });
    let mut rows = vec![Row::SectionHeader(0)];
    rows.extend((0..old_lines.len()).map(Row::Ghost));
    rows.push(Row::FileFooter);
    rows
}

fn build_text_rows(diff: &FileDiff, sections: &[Section]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut previous_end = 0;
    for (section_index, section) in sections.iter().enumerate() {
        if section.range.start > previous_end {
            rows.push(Row::Fold {
                range: previous_end..section.range.start,
            });
        }
        rows.push(Row::SectionHeader(section_index));
        for line_index in section.range.clone() {
            let line = &diff.lines[line_index];
            rows.extend(line.ghosts.iter().map(|ghost| Row::Ghost(ghost.number - 1)));
            if line.ghost_fragment.is_some() {
                rows.push(Row::GhostFragment(line_index));
            }
            rows.push(Row::Line(line_index));
        }
        previous_end = section.range.end;
    }
    if previous_end < diff.lines.len() {
        rows.push(Row::Fold {
            range: previous_end..diff.lines.len(),
        });
    }
    rows.extend(
        diff.trailing_ghosts
            .iter()
            .map(|ghost| Row::Ghost(ghost.number - 1)),
    );
    rows.push(Row::FileFooter);
    rows
}

const TAB_COLUMNS: usize = 4;
const WIDE_CHARACTER_RANGES: &[(u32, u32)] = &[
    (0x1100, 0x115f),
    (0x231a, 0x231b),
    (0x2329, 0x232a),
    (0x23e9, 0x23ec),
    (0x23f0, 0x23f0),
    (0x23f3, 0x23f3),
    (0x25fd, 0x25fe),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267f, 0x267f),
    (0x2693, 0x2693),
    (0x26a1, 0x26a1),
    (0x26aa, 0x26ab),
    (0x26bd, 0x26be),
    (0x26c4, 0x26c5),
    (0x26ce, 0x26ce),
    (0x26d4, 0x26d4),
    (0x26ea, 0x26ea),
    (0x26f2, 0x26f3),
    (0x26f5, 0x26f5),
    (0x26fa, 0x26fa),
    (0x26fd, 0x26fd),
    (0x2705, 0x2705),
    (0x270a, 0x270b),
    (0x2728, 0x2728),
    (0x274c, 0x274c),
    (0x274e, 0x274e),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27b0, 0x27b0),
    (0x27bf, 0x27bf),
    (0x2b1b, 0x2b1c),
    (0x2b50, 0x2b50),
    (0x2b55, 0x2b55),
    (0x2e80, 0x303e),
    (0x3040, 0xa4cf),
    (0xac00, 0xd7a3),
    (0xf900, 0xfaff),
    (0xfe10, 0xfe19),
    (0xfe30, 0xfe6f),
    (0xff01, 0xff60),
    (0xffe0, 0xffe6),
    (0x16fe0, 0x18dff),
    (0x1aff0, 0x1b2ff),
    (0x1f004, 0x1f004),
    (0x1f0cf, 0x1f0cf),
    (0x1f18e, 0x1f18e),
    (0x1f191, 0x1f19a),
    (0x1f200, 0x1f251),
    (0x1f300, 0x1faff),
    (0x20000, 0x3fffd),
];

fn is_wide_character(character: char) -> bool {
    let code_point = character as u32;
    let range_index = WIDE_CHARACTER_RANGES.partition_point(|(_, end)| *end < code_point);
    WIDE_CHARACTER_RANGES
        .get(range_index)
        .is_some_and(|(start, _)| *start <= code_point)
}

fn display_columns_from(text: &str, mut columns: usize) -> usize {
    for character in text.chars() {
        if character == '\t' {
            columns += TAB_COLUMNS - columns % TAB_COLUMNS;
        } else if is_wide_character(character) {
            columns += 2;
        } else {
            columns += 1;
        }
    }
    columns
}

fn longest_line_columns(lines: &[CodeLine], old_lines: &[OldLine]) -> usize {
    let mut longest = 0;
    for line in lines {
        longest = longest.max(display_columns_from(&line.text, 0));
        if let Some(fragment) = &line.ghost_fragment {
            let prefix_columns = display_columns_from(&line.text[..fragment.start], 0);
            longest = longest.max(display_columns_from(&fragment.text, prefix_columns));
        }
    }
    for line in old_lines {
        longest = longest.max(display_columns_from(&line.text, 0));
    }
    longest
}

pub fn build_since_seen(file: &ReviewFile, snapshot: Vec<u8>) -> io::Result<TextBody> {
    let current = file
        .content
        .as_ref()
        .ok_or_else(|| io::Error::other("El archivo no tiene texto"))?;
    let since = build_file(
        file.path.clone(),
        file.status.clone(),
        snapshot,
        current.to_vec(),
    )?;
    match since.body {
        FileBody::Text(body) => Ok(Arc::unwrap_or_clone(body)),
        _ => Err(io::Error::other("La copia vista no es texto")),
    }
}
