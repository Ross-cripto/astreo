use std::{collections::HashMap, io, ops::Range, path::Path, sync::OnceLock};
use tree_sitter::{Language, Query};
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

pub const HIGHLIGHT_LIMIT: usize = 1024 * 1024;
const CAPTURES: &[&str] = &[
    "keyword",
    "string",
    "function",
    "method",
    "type",
    "constructor",
    "number",
    "constant.numeric",
    "float",
    "punctuation",
    "operator",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntaxToken {
    Code,
    Keyword,
    String,
    Function,
    Type,
    Number,
    Punctuation,
}

#[derive(Clone, Debug)]
pub struct SyntaxSpan {
    pub range: Range<usize>,
    pub token: SyntaxToken,
}

pub struct LanguageSpec {
    pub name: &'static str,
    pub language: Language,
    pub highlights: String,
    pub tags: String,
    configuration: OnceLock<Result<HighlightConfiguration, String>>,
    query: OnceLock<Result<Query, String>>,
}

pub fn language_for_path(path: &Path) -> Option<&'static LanguageSpec> {
    static LANGUAGES: OnceLock<HashMap<&'static str, LanguageSpec>> = OnceLock::new();
    let extension = path.extension()?.to_str()?;
    let canonical = match extension {
        "ts" => "ts",
        "tsx" => "tsx",
        "js" | "jsx" | "mjs" | "cjs" => "js",
        "py" => "py",
        "rs" => "rs",
        "go" => "go",
        "swift" => "swift",
        "java" => "java",
        "kt" | "kts" => "kt",
        "rb" => "rb",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cs" => "cs",
        _ => return None,
    };
    LANGUAGES
        .get_or_init(|| {
            let mut languages = HashMap::new();
            for extension in [
                "ts", "tsx", "js", "py", "rs", "go", "swift", "java", "kt", "rb", "c", "cpp", "cs",
            ] {
                if let Some(spec) = build_language_spec(extension) {
                    languages.insert(extension, spec);
                }
            }
            languages
        })
        .get(canonical)
}

fn build_language_spec(extension: &str) -> Option<LanguageSpec> {
    let (name, language, highlights, tags) = match extension {
        "ts" | "tsx" => {
            let language = if extension == "tsx" {
                tree_sitter_typescript::LANGUAGE_TSX
            } else {
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT
            };
            let jsx_highlights = if extension == "tsx" {
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY
            } else {
                ""
            };
            (
                "typescript",
                language.into(),
                format!(
                    "{}\n{}\n{}",
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                    jsx_highlights,
                    tree_sitter_typescript::HIGHLIGHTS_QUERY
                ),
                format!(
                    "{}\n{}",
                    tree_sitter_javascript::TAGS_QUERY,
                    tree_sitter_typescript::TAGS_QUERY
                ),
            )
        }
        "js" | "jsx" | "mjs" | "cjs" => (
            "javascript",
            tree_sitter_javascript::LANGUAGE.into(),
            format!(
                "{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY
            ),
            tree_sitter_javascript::TAGS_QUERY.to_owned(),
        ),
        "py" => (
            "python",
            tree_sitter_python::LANGUAGE.into(),
            tree_sitter_python::HIGHLIGHTS_QUERY.to_owned(),
            tree_sitter_python::TAGS_QUERY.to_owned(),
        ),
        "rs" => (
            "rust",
            tree_sitter_rust::LANGUAGE.into(),
            tree_sitter_rust::HIGHLIGHTS_QUERY.to_owned(),
            tree_sitter_rust::TAGS_QUERY.to_owned(),
        ),
        "go" => (
            "go",
            tree_sitter_go::LANGUAGE.into(),
            tree_sitter_go::HIGHLIGHTS_QUERY.to_owned(),
            tree_sitter_go::TAGS_QUERY.to_owned(),
        ),
        "swift" => (
            "swift",
            tree_sitter_swift::LANGUAGE.into(),
            tree_sitter_swift::HIGHLIGHTS_QUERY.to_owned(),
            tree_sitter_swift::TAGS_QUERY.to_owned(),
        ),
        "java" => (
            "java",
            tree_sitter_java::LANGUAGE.into(),
            tree_sitter_java::HIGHLIGHTS_QUERY.to_owned(),
            tree_sitter_java::TAGS_QUERY.to_owned(),
        ),
        "kt" | "kts" => (
            "kotlin",
            tree_sitter_kotlin_ng::LANGUAGE.into(),
            include_str!("queries/kotlin/highlights.scm").to_owned(),
            include_str!("queries/kotlin/sections.scm").to_owned(),
        ),
        "rb" => (
            "ruby",
            tree_sitter_ruby::LANGUAGE.into(),
            tree_sitter_ruby::HIGHLIGHTS_QUERY.to_owned(),
            tree_sitter_ruby::TAGS_QUERY.to_owned(),
        ),
        "c" | "h" => (
            "c",
            tree_sitter_c::LANGUAGE.into(),
            tree_sitter_c::HIGHLIGHT_QUERY.to_owned(),
            tree_sitter_c::TAGS_QUERY.to_owned(),
        ),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => (
            "cpp",
            tree_sitter_cpp::LANGUAGE.into(),
            format!(
                "{}\n{}",
                tree_sitter_c::HIGHLIGHT_QUERY,
                tree_sitter_cpp::HIGHLIGHT_QUERY
            ),
            tree_sitter_cpp::TAGS_QUERY.to_owned(),
        ),
        "cs" => (
            "csharp",
            tree_sitter_c_sharp::LANGUAGE.into(),
            tree_sitter_c_sharp::HIGHLIGHTS_QUERY.to_owned(),
            tree_sitter_c_sharp::TAGS_QUERY.to_owned(),
        ),
        _ => return None,
    };
    Some(LanguageSpec {
        name,
        language,
        highlights,
        tags,
        configuration: OnceLock::new(),
        query: OnceLock::new(),
    })
}

impl LanguageSpec {
    fn highlight_configuration(&self) -> io::Result<&HighlightConfiguration> {
        self.configuration
            .get_or_init(|| {
                let mut configuration = HighlightConfiguration::new(
                    self.language.clone(),
                    self.name,
                    &self.highlights,
                    "",
                    "",
                )
                .map_err(|error| error.to_string())?;
                configuration.configure(CAPTURES);
                Ok(configuration)
            })
            .as_ref()
            .map_err(|error| io::Error::other(error.clone()))
    }

    pub fn section_query(&self) -> io::Result<&Query> {
        self.query
            .get_or_init(|| {
                Query::new(&self.language, &self.tags).map_err(|error| error.to_string())
            })
            .as_ref()
            .map_err(|error| io::Error::other(error.clone()))
    }
}

fn token_for_capture(capture: &str) -> SyntaxToken {
    if capture.starts_with("keyword") {
        SyntaxToken::Keyword
    } else if capture.starts_with("string") {
        SyntaxToken::String
    } else if capture.starts_with("function") || capture.starts_with("method") {
        SyntaxToken::Function
    } else if capture.starts_with("type") || capture == "constructor" {
        SyntaxToken::Type
    } else if matches!(capture, "number" | "constant.numeric" | "float") {
        SyntaxToken::Number
    } else if capture.starts_with("punctuation") || capture == "operator" {
        SyntaxToken::Punctuation
    } else {
        SyntaxToken::Code
    }
}

pub fn highlight(path: &Path, source: &str) -> io::Result<Vec<SyntaxSpan>> {
    if source.len() > HIGHLIGHT_LIMIT {
        return Ok(Vec::new());
    }
    let Some(spec) = language_for_path(path) else {
        return Ok(Vec::new());
    };
    let configuration = spec.highlight_configuration()?;
    let mut highlighter = Highlighter::new();
    let events = highlighter
        .highlight(configuration, source.as_bytes(), None, |_| None)
        .map_err(io::Error::other)?;
    let mut stack = Vec::new();
    let mut spans = Vec::new();
    for event in events {
        match event.map_err(io::Error::other)? {
            HighlightEvent::HighlightStart(highlight) => {
                stack.push(token_for_capture(CAPTURES[highlight.0]))
            }
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => spans.push(SyntaxSpan {
                range: start..end,
                token: stack.last().copied().unwrap_or(SyntaxToken::Code),
            }),
        }
    }
    Ok(spans)
}

pub fn line_spans(spans: &[SyntaxSpan], range: Range<usize>) -> Vec<SyntaxSpan> {
    let first = spans.partition_point(|span| span.range.end <= range.start);
    spans[first..]
        .iter()
        .take_while(|span| span.range.start < range.end)
        .map(|span| SyntaxSpan {
            range: span.range.start.max(range.start) - range.start
                ..span.range.end.min(range.end) - range.start,
            token: span.token,
        })
        .collect()
}
