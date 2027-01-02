//! How much of what a task found gets to the person. It is chosen in the job, and a bot that answers
//! with more is cut here.

use std::sync::Arc;

use super::{Brings, Finding, Piece, View};

const LONGEST_LINE: usize = 200;

/// With `asks`, its words are a question and why, and stay whole.
pub(super) fn cut(pieces: &mut Vec<Arc<Piece>>, view: View, asks: bool, news: &mut Option<Brings>) {
	if !asks {
		one_line(pieces);
	}
	let last_chart = pieces
		.iter()
		.rposition(|piece| matches!(**piece, Piece::Chart(_)));
	let mut at = 0;
	pieces.retain(|piece| {
		let keep = match **piece {
			Piece::Finding(_) | Piece::Rows(_) | Piece::Pictures { .. } => view == View::Card,
			Piece::Chart(_) => match view {
				View::Card => true,
				View::Chart => Some(at) == last_chart,
				View::Sentence => false,
			},
			_ => true,
		};
		at += 1;
		keep
	});
	let Some(brings) = news else {
		return;
	};
	match view {
		View::Sentence => {
			brings.detail.clear();
			if !pieces.iter().any(|piece| matches!(**piece, Piece::Text(_))) {
				pieces.push(Arc::new(Piece::Text(brings.title.clone())));
			}
		}
		View::Card => {
			let has_card = pieces.iter().any(|piece| {
				matches!(
					**piece,
					Piece::Finding(_) | Piece::Rows(_) | Piece::Chart(_) | Piece::Pictures { .. }
				)
			});
			if !has_card {
				pieces.push(Arc::new(Piece::Finding(Finding {
					title: brings.title.clone(),
					detail: brings.detail.clone(),
					new: false,
					lines: Vec::new(),
					fails: None,
				})));
			}
		}
		View::Chart => {}
	}
}

/// All it said becomes the first line of it.
fn one_line(pieces: &mut Vec<Arc<Piece>>) {
	let line = pieces.iter().find_map(|piece| match &**piece {
		Piece::Text(text) => text.lines().map(str::trim).find(|line| !line.is_empty()),
		_ => None,
	});
	let mut line = line.map(|line| match line.char_indices().nth(LONGEST_LINE) {
		Some((end, _)) => format!("{}…", line[..end].trim_end()),
		None => line.to_owned(),
	});
	pieces.retain_mut(|piece| {
		if !matches!(**piece, Piece::Text(_)) {
			return true;
		}
		let Some(line) = line.take() else {
			return false;
		};
		*piece = Arc::new(Piece::Text(line));
		true
	});
}
