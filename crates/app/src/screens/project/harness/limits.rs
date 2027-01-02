//! What a limit watches, in the person's words and with its patterns as they are written.

use astreo_engine::limits::{Branches, Limit, Watch};
use astreo_ui::{ActiveTheme, IconName, TextExt, icon, inline_code};
use gpui::{App, Div, SharedString, div, prelude::*, px};

use crate::text::harness as text;

/// How many patterns show before a list is opened.
pub const FEW: usize = 4;

/// The words of a limit, in order.
enum Part {
	Words(SharedString),
	Patterns(Vec<String>),
}

fn words(text: impl Into<SharedString>) -> Part {
	Part::Words(text.into())
}

fn parts(watch: &Watch, cx: &App) -> Vec<Part> {
	let but = |parts: &mut Vec<Part>, except: &[String]| {
		if !except.is_empty() {
			parts.extend([words(text::but(cx)), Part::Patterns(except.to_vec())]);
		}
	};
	match watch {
		Watch::Command { like } => vec![words(text::run(cx)), Part::Patterns(like.clone())],
		Watch::Path { does, like, except } => {
			let mut parts = vec![
				words(text::path_uses(does, cx)),
				Part::Patterns(like.clone()),
			];
			but(&mut parts, except);
			parts
		}
		Watch::Outside { does } => vec![words(format!(
			"{} {}",
			text::path_uses(does, cx),
			text::outside(cx)
		))],
		Watch::Branch { does, names } => {
			let (names, patterns) = match names {
				Branches::Any => (text::any_branch(cx), None),
				Branches::Protected => (text::protected_branch(cx), None),
				Branches::Like(like) => (text::the_branch(cx), Some(Part::Patterns(like.clone()))),
			};
			let does = text::branch_uses(does, cx);
			let mut parts = vec![words(format!("{does} {names}"))];
			parts.extend(patterns);
			parts
		}
		Watch::Host {
			like,
			except,
			sending,
		} => {
			let does = if *sending {
				text::send_to(cx)
			} else {
				text::connect_to(cx)
			};
			let mut parts = if like.iter().any(|like| like == "*") {
				vec![words(format!("{does} {}", text::any_site(cx)))]
			} else {
				vec![words(does), Part::Patterns(like.clone())]
			};
			but(&mut parts, except);
			parts
		}
		Watch::Secret => vec![words(text::secret(cx))],
		Watch::Amount { of, at } => vec![words(text::amount(*of, *at, cx))],
	}
}

fn watch_icon(watch: &Watch) -> IconName {
	match watch {
		Watch::Command { .. } => IconName::Terminal,
		Watch::Path { .. } => IconName::File,
		Watch::Outside { .. } => IconName::Folder,
		Watch::Branch { .. } => IconName::Branch,
		Watch::Host { .. } => IconName::Globe,
		Watch::Secret => IconName::Key,
		Watch::Amount { .. } => IconName::Overview,
	}
}

/// Whether [`limit_row`] leaves something out while it is not `whole`.
pub fn is_long(limit: &Limit) -> bool {
	let lists = match &limit.watch {
		Watch::Command { like } => [like.len(), 0],
		Watch::Path { like, except, .. } | Watch::Host { like, except, .. } => {
			[like.len(), except.len()]
		}
		Watch::Branch {
			names: Branches::Like(like),
			..
		} => [like.len(), 0],
		_ => [0, 0],
	};
	lists.into_iter().any(|length| length > FEW)
}

/// A limit in one row: what it watches and what happens then.
pub fn limit_row(limit: &Limit, whole: bool, cx: &App) -> Div {
	let theme = cx.theme();
	let mut sentence = div()
		.flex_1()
		.min_w_0()
		.flex()
		.flex_wrap()
		.items_center()
		.gap_x(px(6.))
		.gap_y(px(4.))
		.type_size(13., 20.);
	for part in parts(&limit.watch, cx) {
		match part {
			Part::Words(words) => sentence = sentence.child(div().max_w_full().child(words)),
			Part::Patterns(patterns) => {
				let shown = if whole { patterns.len() } else { FEW };
				let more = patterns.len().saturating_sub(shown);
				sentence = sentence
					.children(patterns.into_iter().take(shown).map(|pattern| {
						inline_code(pattern, 12., cx)
							.max_w_full()
							.truncate()
							.line_height(px(18.))
					}))
					.when(more > 0, |sentence| {
						sentence.child(
							div()
								.small()
								.text_color(theme.text_3)
								.child(format!("+{more}")),
						)
					});
			}
		}
	}
	div()
		.flex()
		.gap(px(10.))
		.child(
			div()
				.flex_none()
				.flex()
				.items_center()
				.h(px(20.))
				.child(icon(watch_icon(&limit.watch)).color(theme.text_3)),
		)
		.child(sentence)
		.child(
			div()
				.flex_none()
				.type_size(12., 20.)
				.text_color(theme.text_3)
				.child(text::act(limit.act, cx)),
		)
}

/// What of a limit is not in others that do the same: nothing when they have all of it.
pub fn missing(limit: &Limit, others: &[Limit]) -> Option<Limit> {
	let same = others.iter().filter(|other| other.act == limit.act);
	let mut left = limit.clone();
	for other in same {
		if other.watch == limit.watch {
			return None;
		}
		match (&mut left.watch, &other.watch) {
			(Watch::Command { like }, Watch::Command { like: others }) => {
				like.retain(|like| !others.contains(like));
			}
			(
				Watch::Path { does, like, except },
				Watch::Path {
					does: other_does,
					like: others,
					except: other_except,
				},
			) if does == other_does && except == other_except => {
				like.retain(|like| !others.contains(like));
			}
			_ => {}
		}
	}
	let empty = match &left.watch {
		Watch::Command { like } | Watch::Path { like, .. } => like.is_empty(),
		_ => false,
	};
	(!empty).then_some(left)
}

#[cfg(test)]
mod tests {
	use astreo_engine::limits::{Act, PathUse};

	use super::*;

	fn commands(act: Act, like: &[&str]) -> Limit {
		Limit {
			watch: Watch::Command {
				like: like.iter().map(|like| (*like).to_owned()).collect(),
			},
			act,
		}
	}

	#[test]
	fn only_what_changes_of_a_list_is_missing() {
		let old = commands(Act::Stop, &["sudo", "doas", "crontab *"]);
		let new = [commands(Act::Stop, &["doas", "sudo"])];
		assert_eq!(
			missing(&old, &new),
			Some(commands(Act::Stop, &["crontab *"]))
		);
		assert_eq!(missing(&new[0], &[old]), None);
	}

	#[test]
	fn a_limit_that_acts_in_another_way_or_lets_something_out_is_missing_whole() {
		let old = commands(Act::Stop, &["sudo"]);
		assert_eq!(
			missing(&old, &[commands(Act::Ask, &["sudo"])]),
			Some(old.clone())
		);
		let path = |except: &[&str]| Limit {
			watch: Watch::Path {
				does: vec![PathUse::Write],
				like: vec!["data/**".into()],
				except: except.iter().map(|path| (*path).to_owned()).collect(),
			},
			act: Act::Stop,
		};
		let (old, new) = (path(&[]), path(&["data/tmp/**"]));
		assert_eq!(missing(&old, std::slice::from_ref(&new)), Some(old.clone()));
		assert_eq!(missing(&new, &[old]), Some(new));
	}
}
