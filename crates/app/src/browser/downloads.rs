//! What a page leaves to be kept: the person says where, or lets it go.

use std::{
	env,
	path::{Path, PathBuf},
	sync::Arc,
};

use astreo_engine::browser::{Download, Page};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, button, float, icon, icon_button,
};
use gpui::{Context, Div, SharedString, div, prelude::*, px};

use super::PageView;
use crate::text::{browser as text, failure};

/// The most that are in sight at once: the last ones.
const SHOWN: usize = 3;

/// `not_kept` is the one that could not be left where the person wanted.
pub(super) fn list(
	page: &Arc<Page>,
	downloads: &[Download],
	not_kept: Option<&str>,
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
			.children(last.iter().map(|download| {
				let not_kept = not_kept == Some(&*download.id);
				row(page, download, not_kept, cx)
			})),
	)
}

fn row(page: &Arc<Page>, download: &Download, not_kept: bool, cx: &Context<PageView>) -> Div {
	let theme = cx.theme();
	let id: SharedString = download.id.clone().into();
	let forget = {
		let (page, id) = (page.clone(), download.id.clone());
		move || page.forget_download(&id)
	};
	let keep = download.file.is_some().then(|| {
		let download = download.clone();
		button(("keep-download", hash(&id)), text::keep(cx))
			.on_click(cx.listener(move |_, _, _, cx| keep(&download, cx)))
	});
	let state = match (&download.file, download.failed) {
		(_, true) => Some((text::not_downloaded(cx), theme.bad_ink)),
		_ if not_kept => Some((text::not_kept(cx), theme.bad_ink)),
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

fn keep(download: &Download, cx: &mut Context<PageView>) {
	let home = env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
	let downloads = home.join("Downloads");
	let folder = if downloads.is_dir() { downloads } else { home };
	// The page chose the name, and it isn't a path.
	let name = Path::new(&download.name).file_name();
	let chosen = cx.prompt_for_new_path(&folder, name.and_then(|name| name.to_str()));
	let id = download.id.clone();
	cx.spawn(async move |this, cx| {
		let Ok(Ok(Some(to))) = chosen.await else {
			return;
		};
		let Ok(page) = this.update(cx, |this, cx| {
			this.not_kept = None;
			cx.notify();
			this.page.clone()
		}) else {
			return;
		};
		let keeping = {
			let (page, id) = (page.clone(), id.clone());
			cx.background_spawn(async move { page.keep_download(&id, &to) })
		};
		if keeping.await.is_ok() {
			return page.forget_download(&id);
		}
		// It stays in the list, to choose another place.
		let told = this.update(cx, |this, cx| {
			this.not_kept = Some(id);
			cx.notify();
		});
		told.ok();
	})
	.detach();
}
