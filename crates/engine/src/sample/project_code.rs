//! The files of `recetario` on the branch `exportar-pdf`, with `Pasos.tsx` open.

use std::{sync::Arc, time::SystemTime};

use crate::{
	CodeText, LineChange,
	project::{Blame, BlameCommit, Content, Encoding, Tree},
};

pub const BRANCH: &str = "exportar-pdf";

/// The files in tabs, the first one open.
pub const OPEN: [&str; 3] = [
	"src/receta/Pasos.tsx",
	"src/receta/Receta.tsx",
	"src/receta/imprimir.css",
];

pub fn tree() -> Tree {
	let paths = [
		".gitignore",
		"CLAUDE.md",
		"README.md",
		"index.html",
		"package.json",
		"pruebas/Receta.test.tsx",
		"publico/icono.svg",
		"src/App.tsx",
		"src/compra/Lista.tsx",
		"src/datos/recetas.json",
		"src/main.tsx",
		"src/receta/BotonPdf.tsx",
		"src/receta/Foto.tsx",
		"src/receta/Pasos.tsx",
		"src/receta/Receta.tsx",
		"src/receta/imprimir.css",
		"tsconfig.json",
	];
	Tree::from_paths(paths.map(Box::from).to_vec())
}

/// What the tree marks: new files as added, changed ones as the same file with other content.
pub fn marks() -> Vec<(&'static str, LineChange)> {
	use LineChange::{Added, Same};
	vec![
		("src/receta/BotonPdf.tsx", Added),
		("src/receta/Foto.tsx", Same),
		("src/receta/imprimir.css", Same),
		("src/receta/Pasos.tsx", Same),
		("src/receta/Receta.tsx", Same),
	]
}

/// `Pasos.tsx` with its colors, which [`content`] is without.
pub fn code() -> Vec<CodeText> {
	serde_json::from_str(include_str!("pasos.json")).expect("the sample is valid")
}

pub fn content() -> Content {
	let lines: Vec<Arc<str>> = code().into_iter().map(|line| line.text).collect();
	Content::Text {
		text: lines.join("\n").into(),
		encoding: Encoding::Utf8,
	}
}

/// The bar beside each changed line, by its number: a line that is new, or one that was other.
pub fn bars() -> Vec<(u32, bool)> {
	let new = [1, 2, 5, 6, 7, 8, 9, 10, 11, 12, 18, 19];
	let changed = [3, 13, 15, 16, 17];
	let mut bars: Vec<(u32, bool)> = new
		.map(|line| (line, true))
		.into_iter()
		.chain(changed.map(|line| (line, false)))
		.collect();
	bars.sort_unstable();
	bars
}

/// What the task wrote is its last commit, and the rest is from the first.
pub fn blame(now: SystemTime) -> Blame {
	let history = super::history(now).0;
	let commit = |at: usize| {
		let commit = &history.commits[at];
		Arc::new(BlameCommit {
			id: commit.id.clone(),
			author: commit.author.clone(),
			email: commit.email.clone(),
			when: commit.when.max(SystemTime::UNIX_EPOCH),
			summary: commit.summary.clone(),
		})
	};
	let bars = bars();
	let lines = (1..=code().len() as u32)
		.map(|line| Some(u32::from(!bars.iter().any(|bar| bar.0 == line))))
		.collect();
	Blame {
		commits: vec![commit(0), commit(history.commits.len() - 1)],
		lines,
	}
}
