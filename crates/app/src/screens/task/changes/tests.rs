use std::{collections::HashSet, sync::Arc, time::SystemTime};

use astreo_engine::{Changes, Note, NoteId, Row, sample};

use super::{
	page::{Item, Page, places_of},
	tree::{self, Branch},
};

fn changes() -> Arc<Changes> {
	let data = sample::data(SystemTime::now());
	data.changes[&sample::PDF].clone()
}

fn page(changes: &Changes, notes: &[Arc<Note>], split: bool) -> Vec<Item> {
	let order = tree::order(changes);
	let page = Page {
		changes,
		order: &order,
		question: None,
		notes,
		draft: None,
		split,
	};
	page.items()
}

fn steps(changes: &Changes) -> usize {
	let steps = |path: &str| path.ends_with("Pasos.tsx");
	changes
		.files
		.iter()
		.position(|file| steps(&file.path))
		.unwrap()
}

#[test]
fn a_note_goes_right_under_the_last_of_its_lines() {
	let changes = changes();
	let file = steps(&changes);
	let mut note = sample::note(&changes.files[file]).unwrap();
	note.id = NoteId(1);
	for split in [false, true] {
		let items = page(&changes, &[Arc::new(note.clone())], split);
		let at = items
			.iter()
			.position(|item| matches!(item, Item::Note { .. }))
			.unwrap();
		let row = items[at - 1].rows().last().unwrap();
		let Row::Line(line) = &changes.files[file].rows[row] else {
			panic!("it is a fold");
		};
		assert_eq!(line.number, 9);
	}
}

#[test]
fn two_columns_show_every_row_once() {
	let changes = changes();
	let mut shown = vec![Vec::new(); changes.files.len()];
	for item in page(&changes, &[], true) {
		if let Some(file) = item.file() {
			shown[file].extend(item.rows());
		}
	}
	for (file, rows) in changes.files.iter().zip(&mut shown) {
		rows.sort_unstable();
		assert_eq!(*rows, (0..file.rows.len()).collect::<Vec<_>>());
	}
}

#[test]
fn a_closed_folder_hides_what_is_inside() {
	let changes = changes();
	let files = |closed: &[&str]| {
		let closed: HashSet<String> = closed.iter().map(|path| (*path).to_owned()).collect();
		let branches = tree::branches(&changes, &closed).into_iter();
		branches
			.filter(|branch| matches!(branch, Branch::File { .. }))
			.count()
	};
	assert_eq!(files(&[]), changes.files.len());
	assert_eq!(files(&["src/receta"]), 1);
}

#[test]
fn words_are_found_in_any_case() {
	assert_eq!(places_of("hoja", "POR_HOJA; hojas"), [4..8, 10..14]);
	assert_eq!(places_of("ñ", "aÑo").first(), Some(&(1..3)));
	assert!(places_of("", "abc").is_empty());
}

#[test]
fn writing_back_takes_what_was_said() {
	let changes = changes();
	let mut note = sample::note(&changes.files[steps(&changes)]).unwrap();
	(note.id, note.sent) = (NoteId(3), true);
	note.answer = Some("Done".into());
	let reply = note.reply();
	assert_eq!(
		(reply.id, reply.sent, &reply.answer),
		(NoteId(0), false, &None)
	);
	assert_eq!(reply.earlier[0].said, note.text);
	assert_eq!(reply.earlier[0].answered, "Done");
	assert_eq!(reply.span(), note.span());
}
