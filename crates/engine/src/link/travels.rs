//! Whether [`PROTOCOL`] still goes with what travels: two computers with the same number and
//! different types would take one thing for another.
//!
//! It is read in the source: each type from the three that open a message, and those that they name.

use std::{
	collections::{HashMap, HashSet},
	fs,
	path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};
use tree_sitter::{Node, Parser};

use super::talk::PROTOCOL;

/// The number, and a digest of what travels with it.
const KNOWN: (u32, &str) = (1, "5e5860c07c9558b6");

#[derive(Default)]
struct Written {
	file: PathBuf,
	text: String,
	names: Vec<String>,
}

fn sources(folder: &Path) -> Vec<PathBuf> {
	let entries = fs::read_dir(folder).unwrap();
	let paths = entries.map(|entry| entry.unwrap().path());
	paths
		.flat_map(|path| match path.is_dir() {
			true => sources(&path),
			false => vec![path],
		})
		.filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
		.collect()
}

fn is_around(node: &Node) -> bool {
	let kind = node.kind();
	matches!(kind, "attribute_item" | "line_comment" | "block_comment")
}

/// Without what changes nothing in what travels.
fn read(node: Node, source: &str, into: &mut Written) {
	let text = &source[node.byte_range()];
	match node.kind() {
		"line_comment" | "block_comment" | "visibility_modifier" | "," => return,
		"attribute_item" if !text.starts_with("#[serde") => return,
		"type_identifier" => into.names.push(text.into()),
		_ => {}
	}
	if node.child_count() == 0 {
		into.text.push_str(text);
		into.text.push(' ');
	}
	for child in node.children(&mut node.walk()) {
		read(child, source, into);
	}
}

/// By their name, which several can have.
fn types(node: Node, file: &Path, source: &str, all: &mut HashMap<String, Vec<Written>>) {
	if !matches!(node.kind(), "struct_item" | "enum_item" | "type_item") {
		for child in node.children(&mut node.walk()) {
			types(child, file, source, all);
		}
		return;
	}
	let mut written = Written {
		file: file.to_owned(),
		..Written::default()
	};
	let mut can_travel = node.kind() == "type_item";
	let mut before = node.prev_sibling().filter(is_around);
	while let Some(around) = before {
		can_travel |= source[around.byte_range()].contains("Deserialize");
		read(around, source, &mut written);
		before = around.prev_sibling().filter(is_around);
	}
	if can_travel {
		read(node, source, &mut written);
		let name = node.child_by_field_name("name").unwrap();
		let name = source[name.byte_range()].to_owned();
		all.entry(name).or_default().push(written);
	}
}

#[test]
fn what_travels_changes_with_its_number() {
	let mut parser = Parser::new();
	parser
		.set_language(&tree_sitter_rust::LANGUAGE.into())
		.unwrap();
	let mut all = HashMap::new();
	let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
	// What colours the code is apart, and travels too.
	let syntax = folder.join("../../syntax/src");
	for file in sources(&folder).into_iter().chain(sources(&syntax)) {
		let source = fs::read_to_string(&file).unwrap();
		let tree = parser.parse(&source, None).unwrap();
		types(tree.root_node(), &file, &source, &mut all);
	}

	let talk = folder.join("link/talk.rs");
	let mut names = ["Hello", "Ask", "Tell"].map(|name| (name, &*talk)).to_vec();
	let (mut seen, mut travels) = (HashSet::new(), Vec::new());
	while let Some((name, from)) = names.pop() {
		let those = all.get(name).map_or(&[][..], Vec::as_slice);
		// Of several with the name, it is the one of the same file. If none is, it may be any.
		let is_here = those.iter().any(|it| it.file == from);
		for written in those.iter().filter(|it| !is_here || it.file == from) {
			if seen.insert(std::ptr::from_ref(written)) {
				travels.push(&*written.text);
				names.extend(written.names.iter().map(|it| (&**it, &*written.file)));
			}
		}
	}
	for known in [
		"enum Command {",
		"enum Update {",
		"struct World {",
		"struct CodeText {",
	] {
		assert!(travels.iter().any(|it| it.contains(known)), "{known}");
	}
	travels.sort_unstable();
	let digest = Sha256::digest(travels.join("\n"));
	let digest: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
	assert_eq!(
		(PROTOCOL, &*digest),
		KNOWN,
		"what two computers say to each other changed: raise `PROTOCOL` if a release has that number, \
		 and write in `KNOWN` what is on the left"
	);
}
