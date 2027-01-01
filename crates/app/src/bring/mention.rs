//! How what was brought shows in a text.

use astreo_engine::{Brought, Part, Written};
use astreo_ui::{ActiveTheme, BotColor, FieldPiece, IconName, Mention, bot, icon};
use gpui::App;

use crate::{look, text::search as text};

/// The name of a file, without its folders.
pub fn name_of(path: &str) -> &str {
	path.rsplit('/').next().unwrap_or(path)
}

/// Something brought, as the one thing it is in the text of a field or a message.
pub fn mention(brought: &Brought, cx: &App) -> Mention {
	let sign = |mention: Mention, name: IconName| {
		mention.mark(13., move |cx| icon(name).size(13.).color(cx.theme().text_2))
	};
	let id = brought.id();
	match brought {
		Brought::File { path } => {
			sign(Mention::new(id, path.clone()), IconName::File).label(name_of(path).to_owned())
		}
		Brought::Lines { path, first, last } => {
			let lines = lines(*first, *last, cx);
			sign(Mention::new(id, format!("{path} {lines}")), IconName::File)
				.label(name_of(path).to_owned())
				.detail(lines)
		}
		Brought::Name { name, .. } => sign(Mention::new(id, name.clone()), IconName::Code),
		Brought::Changes => sign(Mention::new(id, text::the_changes(cx)), IconName::Diff),
		Brought::Preview => sign(Mention::new(id, text::the_preview(cx)), IconName::Globe),
		Brought::Terminal => sign(Mention::new(id, text::the_terminal(cx)), IconName::Terminal),
		Brought::Task { title, .. } => sign(Mention::new(id, title.clone()), IconName::Tasks),
		Brought::Bot {
			name, shape, color, ..
		} => {
			let (shape, color) = (look::shape(*shape), BotColor(*color));
			let face = gpui::SharedString::from(id.clone());
			Mention::new(id, name.clone()).mark(15., move |_| bot(face.clone(), shape, color, 15.))
		}
		Brought::Web { what } => sign(Mention::new(id, what.clone()), IconName::Globe),
		Brought::Copy { name, .. } => sign(Mention::new(id, name.clone()), IconName::File),
	}
}

fn lines(first: u32, last: u32, cx: &App) -> String {
	if first == last {
		text::line(first, cx)
	} else {
		text::lines(first, last, cx)
	}
}

pub fn has_brought(written: &Written) -> bool {
	let mut parts = written.parts().iter();
	parts.any(|part| matches!(part, Part::Brought(_)))
}

/// The text of a message, without what was brought.
pub fn text_of(written: &Written) -> String {
	let parts = written.parts().iter().map(|part| match part {
		Part::Text(text) => &**text,
		Part::Brought(_) => "",
	});
	parts.collect()
}

/// What a message says, ready to draw.
pub fn pieces(written: &Written, cx: &App) -> Vec<FieldPiece> {
	let parts = written.parts().iter().map(|part| match part {
		Part::Text(text) => FieldPiece::Text(text.clone()),
		Part::Brought(brought) => FieldPiece::Mention(mention(brought, cx)),
	});
	parts.collect()
}

/// What a field says, to send it.
pub fn written(pieces: Vec<FieldPiece>) -> Written {
	Written::new(pieces.into_iter().map(|piece| match piece {
		FieldPiece::Text(text) => Part::Text(text),
		FieldPiece::Mention(mention) => match Brought::from_id(&mention.id) {
			Some(brought) => Part::Brought(brought),
			None => Part::Text(mention.text.to_string()),
		},
	}))
}
