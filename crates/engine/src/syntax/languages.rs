use std::sync::OnceLock;

use tree_sitter::{Node, Query};
use tree_sitter_language::LanguageFn;

use crate::Token;

/// A language Astreo can colour: its grammar, and what each piece of it is.
pub(super) struct Language {
	pub(super) grammar: tree_sitter::Language,
	pub(super) query: Query,
	/// What each capture of the query says, by its number.
	pub(super) marks: Vec<Mark>,
	/// What the signs and words the query does not name are, by the number of their kind.
	pub(super) signs: Vec<Option<Token>>,
	/// Which kinds of node give a name to the lines inside them, by number.
	pub(super) blocks: Vec<bool>,
	id: Id,
}

#[derive(Clone, Copy)]
pub(super) enum Mark {
	Is(Option<Token>),
	/// A name, which its capitals tell apart: a type, a constant or anything else.
	Name,
	/// A name something is asked to. Here `URL` is a type, not a constant.
	Owner,
	/// What is called. With a capital it builds a type.
	Call,
	/// A tag of markup. With a capital it is a component.
	Tag,
	/// A literal the grammar does not say the kind of.
	Literal,
}

impl Mark {
	fn named(name: &str) -> Self {
		match name {
			"attribute" => Self::Is(Some(Token::Attribute)),
			"punctuation" => Self::Is(Some(Token::Punctuation)),
			"comment" => Self::Is(Some(Token::Comment)),
			"keyword" => Self::Is(Some(Token::Keyword)),
			"function" => Self::Is(Some(Token::Function)),
			"type" => Self::Is(Some(Token::Type)),
			"string" => Self::Is(Some(Token::String)),
			"number" => Self::Is(Some(Token::Number)),
			"name" => Self::Name,
			"owner" => Self::Owner,
			"call" => Self::Call,
			"tag" => Self::Tag,
			"literal" => Self::Literal,
			_ => Self::Is(None),
		}
	}

	pub(super) fn token(self, text: &str) -> Option<Token> {
		let capital = text.chars().next().is_some_and(char::is_uppercase);
		let constant = text.len() > 1
			&& capital
			&& text
				.chars()
				.all(|c| c.is_uppercase() || c.is_ascii_digit() || c == '_');
		match self {
			Self::Is(token) => token,
			Self::Name if matches!(text, "true" | "false" | "null" | "nil") => Some(Token::Number),
			Self::Name if constant => Some(Token::Number),
			Self::Owner if constant && text.contains('_') => Some(Token::Number),
			Self::Name | Self::Owner => capital.then_some(Token::Type),
			Self::Call if capital && !constant => Some(Token::Type),
			Self::Call => Some(Token::Function),
			Self::Tag if capital => Some(Token::Type),
			Self::Tag => Some(Token::Keyword),
			Self::Literal if text.starts_with(['\'', '"', '$']) => Some(Token::String),
			Self::Literal => Some(Token::Number),
		}
	}
}

/// The kinds of node, in any grammar, that say where a line is.
pub(super) const BLOCKS: &[&str] = &[
	"abstract_class_declaration",
	"annotation_type_declaration",
	"atx_heading",
	"block_mapping_pair",
	"call_expression",
	"class",
	"class_declaration",
	"class_definition",
	"class_specifier",
	"companion_object",
	"concept_definition",
	"constructor_declaration",
	"create_function",
	"create_table",
	"create_view",
	"enum_declaration",
	"enum_item",
	"enum_specifier",
	"function_declaration",
	"function_definition",
	"function_expression",
	"function_item",
	"generator_function_declaration",
	"impl_item",
	"init_declaration",
	"interface_declaration",
	"internal_module",
	"keyframes_statement",
	"local_function_statement",
	"macro_definition",
	"media_statement",
	"method",
	"method_declaration",
	"method_definition",
	"mod_item",
	"module",
	"namespace_declaration",
	"namespace_definition",
	"object_declaration",
	"pair",
	"property_declaration",
	"protocol_declaration",
	"record_declaration",
	"rule_set",
	"section",
	"singleton_method",
	"struct_declaration",
	"struct_item",
	"struct_specifier",
	"supports_statement",
	"table",
	"table_array_element",
	"trait_declaration",
	"trait_item",
	"type_alias_declaration",
	"type_spec",
	"union_specifier",
	"variable_declarator",
];

macro_rules! languages {
	($($id:ident: $grammar:expr, [$($query:literal),+];)*) => {
		#[derive(Clone, Copy, Debug, PartialEq, Eq)]
		pub(super) enum Id {
			$($id,)*
		}

		impl Id {
			#[cfg(test)]
			pub(super) const ALL: &[Self] = &[$(Self::$id,)*];

			/// The language, read the first time it is needed.
			pub(super) fn language(self) -> &'static Language {
				match self {
					$(Self::$id => {
						static LANGUAGE: OnceLock<Language> = OnceLock::new();
						LANGUAGE.get_or_init(|| {
							let query = concat!($(include_str!(concat!("queries/", $query, ".scm")), "\n"),+);
							Language::new(self, $grammar, query)
						})
					})*
				}
			}
		}
	};
}

languages! {
	Bash: tree_sitter_bash::LANGUAGE, ["bash"];
	C: tree_sitter_c::LANGUAGE, ["c"];
	CSharp: tree_sitter_c_sharp::LANGUAGE, ["c-sharp"];
	Cpp: tree_sitter_cpp::LANGUAGE, ["c", "cpp"];
	Css: tree_sitter_css::LANGUAGE, ["css"];
	Go: tree_sitter_go::LANGUAGE, ["go"];
	Html: tree_sitter_html::LANGUAGE, ["html"];
	Java: tree_sitter_java::LANGUAGE, ["java"];
	JavaScript: tree_sitter_javascript::LANGUAGE, ["javascript", "javascript-only", "jsx"];
	Json: tree_sitter_json::LANGUAGE, ["json"];
	Kotlin: tree_sitter_kotlin_ng::LANGUAGE, ["kotlin"];
	Markdown: tree_sitter_md::LANGUAGE, ["markdown"];
	MarkdownInline: tree_sitter_md::INLINE_LANGUAGE, ["markdown-inline"];
	Php: tree_sitter_php::LANGUAGE_PHP, ["php"];
	Python: tree_sitter_python::LANGUAGE, ["python"];
	Ruby: tree_sitter_ruby::LANGUAGE, ["ruby"];
	Rust: tree_sitter_rust::LANGUAGE, ["rust"];
	Sql: tree_sitter_sequel::LANGUAGE, ["sql"];
	Swift: tree_sitter_swift::LANGUAGE, ["swift"];
	Toml: tree_sitter_toml_ng::LANGUAGE, ["toml"];
	Tsx: tree_sitter_typescript::LANGUAGE_TSX, ["javascript", "typescript", "jsx"];
	TypeScript: tree_sitter_typescript::LANGUAGE_TYPESCRIPT, ["javascript", "typescript"];
	Yaml: tree_sitter_yaml::LANGUAGE, ["yaml"];
}

impl Id {
	/// The language of a file, by its name or by how it starts.
	pub(super) fn of_file(path: &str, text: &str) -> Option<Self> {
		let name = path.rsplit('/').next().unwrap_or(path);
		let known = match name {
			".bashrc" | ".bash_profile" | ".zshrc" | ".zprofile" | ".profile" | ".envrc" => {
				Some(Self::Bash)
			}
			"Gemfile" | "Rakefile" | "Podfile" | "Fastfile" => Some(Self::Ruby),
			"Cargo.lock" | "poetry.lock" | "uv.lock" | "Pipfile" => Some(Self::Toml),
			".prettierrc" | ".eslintrc" | ".babelrc" | ".swcrc" | "composer.lock"
			| "flake.lock" => Some(Self::Json),
			_ if name == ".env" || name.starts_with(".env.") => Some(Self::Bash),
			_ => None,
		};
		known
			.or_else(|| Self::named(name.rsplit_once('.')?.1))
			.or_else(|| Self::of_script(text))
	}

	/// The language of a word people call it by, or of an extension.
	pub(super) fn named(name: &str) -> Option<Self> {
		Some(match name.to_ascii_lowercase().as_str() {
			"sh" | "bash" | "zsh" | "ksh" | "shell" | "bats" => Self::Bash,
			"c" | "h" => Self::C,
			"cs" | "csharp" | "c#" => Self::CSharp,
			"cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" | "ino" | "c++" => Self::Cpp,
			"css" | "scss" | "less" | "pcss" => Self::Css,
			"go" | "golang" => Self::Go,
			"html" | "htm" | "xhtml" | "vue" | "svelte" | "xml" | "svg" => Self::Html,
			"java" => Self::Java,
			"js" | "jsx" | "mjs" | "cjs" | "javascript" => Self::JavaScript,
			"json" | "jsonc" | "json5" | "webmanifest" | "map" => Self::Json,
			"kt" | "kts" | "kotlin" => Self::Kotlin,
			"md" | "markdown" | "mdx" => Self::Markdown,
			"php" | "phtml" => Self::Php,
			"py" | "pyi" | "python" => Self::Python,
			"rb" | "ruby" | "rake" | "gemspec" => Self::Ruby,
			"rs" | "rust" => Self::Rust,
			"sql" | "psql" | "mysql" | "sqlite" => Self::Sql,
			"swift" => Self::Swift,
			"toml" => Self::Toml,
			"tsx" => Self::Tsx,
			"ts" | "mts" | "cts" | "typescript" => Self::TypeScript,
			"yaml" | "yml" => Self::Yaml,
			_ => return None,
		})
	}

	fn of_script(text: &str) -> Option<Self> {
		let first = text.strip_prefix("#!")?.lines().next()?;
		let mut words = first.split(['/', ' ']).filter(|word| !word.is_empty());
		words.find_map(|word| {
			match word.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') {
				"node" | "bun" => Some(Self::JavaScript),
				"deno" | "ts-node" | "tsx" => Some(Self::TypeScript),
				word => Self::named(word),
			}
		})
	}
}

impl Language {
	fn new(id: Id, grammar: LanguageFn, query: &str) -> Self {
		let grammar = tree_sitter::Language::new(grammar);
		let query = Query::new(&grammar, query).expect("the query fits its grammar");
		let marks = query
			.capture_names()
			.iter()
			.map(|name| Mark::named(name))
			.collect();
		let kinds = 0..grammar.node_kind_count() as u16;
		let signs = kinds
			.clone()
			.map(|kind| {
				let name = grammar.node_kind_for_id(kind)?;
				if grammar.node_kind_is_named(kind) {
					// The grammar of SQL gives a name to each of its words.
					let word = id == Id::Sql && name.starts_with("keyword_");
					return word.then_some(Token::Keyword);
				}
				if name.trim().is_empty() || id.is_prose() {
					return None;
				}
				let word = name.chars().any(char::is_alphabetic);
				Some(if word {
					Token::Keyword
				} else {
					Token::Punctuation
				})
			})
			.collect();
		let blocks = kinds
			.map(|kind| {
				grammar.node_kind_is_named(kind)
					&& grammar
						.node_kind_for_id(kind)
						.is_some_and(|name| BLOCKS.binary_search(&name).is_ok())
			})
			.collect();
		Self {
			grammar,
			query,
			marks,
			signs,
			blocks,
			id,
		}
	}

	/// The language of what is inside a node, when it is not the one of the rest of the file.
	pub(super) fn inner(&self, node: Node, text: &str) -> Option<Id> {
		match (self.id, node.kind()) {
			(Id::Markdown, "inline" | "pipe_table_cell") => Some(Id::MarkdownInline),
			(Id::Markdown, "html_block") | (Id::Php, "text") => Some(Id::Html),
			(Id::Markdown, "code_fence_content") => {
				let block = node.parent()?;
				let mut cursor = block.walk();
				let info = block
					.named_children(&mut cursor)
					.find(|child| child.kind() == "info_string")?;
				let name = text[info.byte_range()]
					.split(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}'))
					.find(|word| !word.is_empty())?;
				Id::named(name)
			}
			(Id::Html, "raw_text") => {
				let element = node.parent()?;
				if element.kind() == "style_element" {
					return Some(Id::Css);
				}
				let open = &text[element.start_byte()..node.start_byte()];
				if open.contains("json") {
					return Some(Id::Json);
				}
				let typed = ["\"ts\"", "'ts'", "typescript"]
					.iter()
					.any(|word| open.contains(word));
				Some(if typed || open.contains("tsx") {
					Id::Tsx
				} else {
					Id::JavaScript
				})
			}
			_ => None,
		}
	}
}

impl Id {
	/// Its signs are those of a text for people, not of code.
	fn is_prose(self) -> bool {
		matches!(self, Self::Markdown | Self::MarkdownInline)
	}
}
