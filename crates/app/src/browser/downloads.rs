//! What a page leaves to be kept: the person says where, or lets it go.

use std::{
	env, fs,
	path::{Path, PathBuf},
	sync::Arc,
};

use astreo_engine::browser::{Download, Page};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, button, float, icon, icon_button,
};
use gpui::{App, Context, Div, SharedString, div, prelude::*, px};

use super::PageView;
use crate::text::{browser as text, failure};

/// The most that are in sight at once: the last ones.
const SHOWN: usize = 3;

pub(super) fn list(
	page: &Arc<Page>,
	downloads: &[Download],
	cx: &mut Context<PageView>,
) -> Option<Div> {
	if downloads.is_empty() {
		return None;
	}
	let last = &downloads[downloads.len().saturating_sub(SHOWN)..];
	Some(
		div()
			.absolute()
			.right(px(12.))
			.bottom(px(12.))
			.max_w(px(340.))
			.flex()
			.flex_col()
			.gap(px(8.))
			.children(last.iter().map(|download| row(page, download, cx))),
	)
}

fn row(page: &Arc<Page>, download: &Download, cx: &App) -> Div {
	let theme = cx.theme();
	let id: SharedString = download.id.clone().into();
	let forget = {
		let (page, id) = (page.clone(), download.id.clone());
		move || page.forget_download(&id)
	};
	let keep = download.file.clone().map(|file| {
		let (name, forget) = (download.name.clone(), forget.clone());
		button(("keep-download", hash(&id)), text::keep(cx))
			.on_click(move |_, _, cx| keep(&file, &name, forget.clone(), cx))
	});
	let state = match (&download.file, download.failed) {
		(_, true) => Some((text::not_downloaded(cx), theme.bad_ink)),
		(None, false) => Some((text::downloading(cx), theme.text_3)),
		_ => None,
	};
	float(cx)
		.occlude()
		.flex()
		.items_center()
		.gap(px(8.))
		.h(px(42.))
		.pl(px(12.))
		.pr(px(7.))
		.rounded(px(12.))
		.sans()
		.type_size(13., 18.)
		.text_color(theme.text_1)
		.child(icon(IconName::File).size(14.).color(theme.text_3))
		.child(div().min_w_0().truncate().child(download.name.clone()))
		.children(state.map(|(text, color)| div().flex_none().text_color(color).child(text)))
		.children(keep)
		.child(
			icon_button(
				("forget-download", hash(&id)),
				IconName::Close,
				failure::close(cx),
			)
			.size(26., 12.)
			.hint(HintSide::Above, HintAlign::Right)
			.on_click(move |_, _, _| forget()),
		)
}

fn hash(id: &str) -> usize {
	use std::hash::{DefaultHasher, Hash, Hasher};

	let mut hasher = DefaultHasher::new();
	id.hash(&mut hasher);
	hasher.finish() as usize
}

fn keep(file: &Path, name: &str, kept: impl FnOnce() + 'static, cx: &mut App) {
	let home = env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
	let downloads = home.join("Downloads");
	let folder = if downloads.is_dir() { downloads } else { home };
	// The page chose the name, and it isn't a path.
	let name = Path::new(name).file_name().and_then(|name| name.to_str());
	let chosen = cx.prompt_for_new_path(&folder, name);
	let file = file.to_owned();
	cx.spawn(async move |cx| {
		let Ok(Ok(Some(to))) = chosen.await else {
			return;
		};
		let copied = cx
			.background_executor()
			.spawn(async move { fs::copy(file, to) })
			.await;
		// What could not be written stays in the list, to choose another place.
		if copied.is_ok() {
			kept();
		}
	})
	.detach();
}
