use super::{
    diff::{FileDiff, LineKind, line_starts},
    syntax::language_for_path,
};
use std::{io, ops::Range, path::Path};
use tree_sitter::{Parser, QueryCursor, StreamingIterator};

const CONTEXT_LINES: usize = 3;
const TITLE_CHARACTERS: usize = 48;

/// Ranges index new lines, so section rows never duplicate nested definitions.
#[derive(Clone, Debug)]
pub struct Section {
    pub title: String,
    pub caption: String,
    pub range: Range<usize>,
    pub is_new: bool,
}

struct Definition {
    title: String,
    range: Range<usize>,
}

struct Region {
    range: Range<usize>,
    title: Option<String>,
    blank_changes: bool,
}

pub fn range_label(range: &Range<usize>, capitalized: bool) -> String {
    if range.is_empty() {
        return String::new();
    }
    let word = if capitalized { "Líneas" } else { "líneas" };
    format!("{word} {}–{}", range.start + 1, range.end)
}

fn definitions(path: &Path, source: &str) -> io::Result<Option<Vec<Definition>>> {
    let Some(spec) = language_for_path(path) else {
        return Ok(None);
    };
    let mut parser = Parser::new();
    parser
        .set_language(&spec.language)
        .map_err(io::Error::other)?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| io::Error::other("No se pudo analizar el archivo"))?;
    let query = spec.section_query()?;
    let names = query.capture_names();
    let starts = line_starts(source);
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), source.as_bytes());
    let mut definitions = Vec::new();
    while let Some(query_match) = matches.next() {
        let name = query_match
            .captures
            .iter()
            .find(|capture| names[capture.index as usize] == "name");
        let definition = query_match
            .captures
            .iter()
            .find(|capture| names[capture.index as usize].starts_with("definition."));
        let (Some(name), Some(definition)) = (name, definition) else {
            continue;
        };
        let capture_name = names[definition.index as usize];
        let is_callable = matches!(capture_name, "definition.function" | "definition.method");
        let symbol = name
            .node
            .utf8_text(source.as_bytes())
            .map_err(io::Error::other)?;
        let title = if is_callable {
            format!("{symbol}()")
        } else {
            symbol.to_owned()
        };
        let mut node = definition.node;
        if node.kind() == "function_declarator" {
            let mut ancestor = node.parent();
            while let Some(parent) = ancestor {
                if parent.kind() == "function_definition" {
                    node = parent;
                    break;
                }
                ancestor = parent.parent();
            }
        }
        let first = starts
            .partition_point(|start| *start <= node.start_byte())
            .saturating_sub(1);
        let end = starts.partition_point(|start| *start < node.end_byte());
        definitions.push(Definition {
            title,
            range: first..end,
        });
    }
    definitions.sort_by(|left, right| {
        left.range
            .start
            .cmp(&right.range.start)
            .then_with(|| right.range.end.cmp(&left.range.end))
    });
    definitions.dedup_by(|left, right| left.range == right.range && left.title == right.title);
    Ok(Some(definitions))
}

pub fn sections_for(path: &Path, source: &str, diff: &FileDiff) -> io::Result<Vec<Section>> {
    let definitions = definitions(path, source)?;
    let supported = definitions.is_some();
    Ok(build_sections(
        diff,
        &definitions.unwrap_or_default(),
        supported,
    ))
}

pub fn hunk_sections(diff: &FileDiff) -> Vec<Section> {
    build_sections(diff, &[], false)
}

fn is_changed(diff: &FileDiff, index: usize) -> bool {
    let line = &diff.lines[index];
    line.kind != LineKind::Context
        || !line.ghosts.is_empty()
        || (index + 1 == diff.lines.len() && !diff.trailing_ghosts.is_empty())
}

fn blank_change(diff: &FileDiff, index: usize) -> bool {
    let line = &diff.lines[index];
    if !line.text.trim().is_empty()
        || line
            .ghosts
            .iter()
            .any(|ghost| !ghost.text.trim().is_empty())
    {
        return false;
    }
    index + 1 != diff.lines.len()
        || diff
            .trailing_ghosts
            .iter()
            .all(|ghost| ghost.text.trim().is_empty())
}

fn collect_regions(diff: &FileDiff, definitions: &[Definition]) -> (Vec<bool>, Vec<Region>) {
    let mut selected = vec![false; definitions.len()];
    let mut active = Vec::<usize>::new();
    let mut next_definition = 0;
    let mut previous_end = 0;
    let mut untitled = Vec::<Region>::new();
    for index in 0..diff.lines.len() {
        while active
            .last()
            .is_some_and(|definition| definitions[*definition].range.end <= index)
        {
            active.pop();
        }
        while next_definition < definitions.len()
            && definitions[next_definition].range.start <= index
        {
            previous_end = previous_end.max(definitions[next_definition].range.end);
            if definitions[next_definition].range.end > index {
                active.push(next_definition);
            }
            next_definition += 1;
        }
        if !is_changed(diff, index) {
            continue;
        }
        if let Some(definition) = active.last() {
            selected[*definition] = true;
            continue;
        }
        let next_start = definitions
            .get(next_definition)
            .map(|definition| definition.range.start)
            .unwrap_or(diff.lines.len());
        let range = index.saturating_sub(CONTEXT_LINES).max(previous_end)
            ..(index + CONTEXT_LINES + 1).min(next_start);
        let blank_changes = blank_change(diff, index);
        if let Some(previous) = untitled.last_mut()
            && range.start <= previous.range.end
        {
            previous.range.end = previous.range.end.max(range.end);
            previous.blank_changes &= blank_changes;
        } else {
            untitled.push(Region {
                range,
                title: None,
                blank_changes,
            });
        }
    }
    (selected, untitled)
}

fn merge_overlapping_definitions(definitions: &[Definition], selected: &[bool]) -> Vec<Region> {
    let mut titled = Vec::<Region>::new();
    for (definition, selected) in definitions.iter().zip(selected) {
        if !*selected {
            continue;
        }
        if let Some(previous) = titled.last_mut()
            && definition.range.start < previous.range.end
        {
            previous.range.end = previous.range.end.max(definition.range.end);
        } else {
            titled.push(Region {
                range: definition.range.clone(),
                title: Some(definition.title.clone()),
                blank_changes: false,
            });
        }
    }
    titled
}

fn absorb_blank_regions(untitled: Vec<Region>, mut titled: Vec<Region>) -> Vec<Region> {
    let mut regions = Vec::new();
    let mut following = 0;
    for region in untitled {
        while following < titled.len() && titled[following].range.end <= region.range.start {
            following += 1;
        }
        if region.blank_changes {
            if let Some(next) = titled.get_mut(following)
                && next.range.start == region.range.end
            {
                next.range.start = region.range.start;
                continue;
            }
            if following > 0 && titled[following - 1].range.end == region.range.start {
                titled[following - 1].range.end = region.range.end;
                continue;
            }
        }
        regions.push(region);
    }
    regions.extend(titled);
    regions
}

fn build_sections(diff: &FileDiff, definitions: &[Definition], supported: bool) -> Vec<Section> {
    let (selected, untitled) = collect_regions(diff, definitions);
    let titled = merge_overlapping_definitions(definitions, &selected);
    let mut regions = absorb_blank_regions(untitled, titled);
    regions.sort_by_key(|region| region.range.start);
    regions
        .into_iter()
        .map(|region| section_from_region(diff, region, supported))
        .collect()
}

fn section_from_region(diff: &FileDiff, region: Region, supported: bool) -> Section {
    let range = region.range;
    let lines = &diff.lines[range.clone()];
    let is_new = lines.iter().all(|line| line.kind == LineKind::Added);
    let symbol = if supported {
        region.title.or_else(|| {
            lines
                .iter()
                .find(|line| !line.text.trim().is_empty())
                .map(|line| line.text.trim().chars().take(TITLE_CHARACTERS).collect())
        })
    } else {
        None
    };
    let caption = if symbol.is_none() {
        if is_new {
            "Nueva".into()
        } else {
            String::new()
        }
    } else if is_new {
        format!("Nueva · {}", range_label(&range, false))
    } else {
        range_label(&range, true)
    };
    Section {
        title: symbol.unwrap_or_else(|| range_label(&range, true)),
        caption,
        range,
        is_new,
    }
}
