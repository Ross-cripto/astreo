//! The functions and types that a file has, to find one by its name.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tree_sitter::Node;

use super::{DEEPEST, LONGEST_NAME, Syntax, name_node};

/// Something with a name in the code of a file, and its lines, both in and counting from 1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
	pub name: Box<str>,
	pub kind: NameKind,
	pub path: Arc<str>,
	pub first: u32,
	pub last: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NameKind {
	Function,
	Type,
}

/// A file with more than these was written by a program.
const MOST: usize = 2_000;

const FUNCTIONS: &[&str] = &[
	"constructor_declaration",
	"create_function",
	"function_declaration",
	"function_definition",
	"function_expression",
	"function_item",
	"generator_function_declaration",
	"local_function_statement",
	"macro_definition",
	"method",
	"method_declaration",
	"method_definition",
	"singleton_method",
];
const TYPES: &[&str] = &[
	"abstract_class_declaration",
	"class",
	"class_declaration",
	"class_definition",
	"class_specifier",
	"create_table",
	"create_view",
	"enum_declaration",
	"enum_item",
	"enum_specifier",
	"interface_declaration",
	"object_declaration",
	"protocol_declaration",
	"record_declaration",
	"struct_declaration",
	"struct_item",
	"struct_specifier",
	"trait_declaration",
	"trait_item",
	"type_alias_declaration",
	"type_spec",
	"union_specifier",
];

/// The functions and types of a file, in order. None when it is in no language that is known.
pub(crate) fn names(path: &str, text: &str) -> Vec<Named> {
	let mut found = Vec::new();
	if let Some(syntax) = Syntax::of_file(path, text, None) {
		add(&syntax, &path.into(), text, 0, 0, &mut found);
	}
	found
}

fn add(
	syntax: &Syntax,
	path: &Arc<str>,
	text: &str,
	line: usize,
	depth: usize,
	found: &mut Vec<Named>,
) {
	let mut cursor = syntax.tree.walk();
	loop {
		let node = cursor.node();
		if found.len() == MOST {
			return;
		}
		if let Some(kind) = kind(node)
			&& let Some(name) = name_node(node).and_then(|name| text.get(name.byte_range()))
			&& !name.is_empty()
			&& name.len() <= LONGEST_NAME
			&& !name.contains(char::is_whitespace)
		{
			found.push(Named {
				name: name.into(),
				kind,
				path: path.clone(),
				first: (line + node.start_position().row + 1) as u32,
				last: (line + node.end_position().row + 1) as u32,
			});
		}
		if depth < DEEPEST
			&& let Some(id) = syntax.language.inner(node, text)
			&& let Some(inner) = Syntax::new(id, &text[node.byte_range()], None)
		{
			let line = line + node.start_position().row;
			add(
				&inner,
				path,
				&text[node.byte_range()],
				line,
				depth + 1,
				found,
			);
		} else if cursor.goto_first_child() {
			continue;
		}
		while !cursor.goto_next_sibling() {
			if !cursor.goto_parent() {
				return;
			}
		}
	}
}

fn kind(node: Node) -> Option<NameKind> {
	let kind = node.kind();
	if !node.is_named() {
		None
	} else if kind == "variable_declarator" {
		// `const receta = () => {}` is a function for everybody who writes it.
		node.child_by_field_name("value")
			.is_some_and(|value| matches!(value.kind(), "arrow_function" | "function_expression"))
			.then_some(NameKind::Function)
	} else if FUNCTIONS.binary_search(&kind).is_ok() {
		Some(NameKind::Function)
	} else if TYPES.binary_search(&kind).is_ok() {
		Some(NameKind::Type)
	} else {
		None
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn of(path: &str, text: &str) -> Vec<(String, NameKind, u32, u32)> {
		names(path, text)
			.into_iter()
			.map(|it| (it.name.into(), it.kind, it.first, it.last))
			.collect()
	}

	#[test]
	fn functions_and_types_are_found_with_their_lines() {
		use NameKind::{Function, Type};
		assert!(FUNCTIONS.is_sorted() && TYPES.is_sorted());

		let code = "const width = 3;\nexport const shrink = async (photo) => {\n  return photo;\n};\n\
			class Photo {\n  load() {}\n}\nexport default function Page() {}\n";
		assert_eq!(
			of("a.tsx", code),
			[
				("shrink".into(), Function, 2, 4),
				("Photo".into(), Type, 5, 7),
				("load".into(), Function, 6, 6),
				("Page".into(), Function, 8, 8),
			]
		);

		let code = "struct Engine;\nimpl Engine {\n\tfn start() {\n\t}\n}\n";
		assert_eq!(
			of("a.rs", code),
			[
				("Engine".into(), Type, 1, 1),
				("start".into(), Function, 3, 4),
			]
		);

		let code = "char *name(void) {\n}\n";
		assert_eq!(of("a.c", code), [("name".into(), Function, 1, 2)]);

		let code = "<p></p>\n<script>\nfunction open() {\n}\n</script>\n";
		assert_eq!(of("a.html", code), [("open".into(), Function, 3, 4)]);

		assert!(of("a.txt", "function no() {}").is_empty());
	}
}
