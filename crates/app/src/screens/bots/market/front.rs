//! The market as it opens: the search, what is for a project of the person, and its sections.

use std::sync::Arc;

use astreo_engine::{AgentRequest, Agents, Command, Listing, Machine, Section};
use astreo_ui::{ActiveTheme, ButtonKind, IconName, TextExt, agent_mark, button, icon, tile};
use gpui::{
	AnyElement, App, Context, Div, Role, SharedString, Stateful, Window, div, prelude::*, px,
};

use super::{BANNER, MarketScreen, column, matches, scroll};
use crate::{
	look,
	state::{MarketPage, Screen},
	text::{agents as words, plain},
};

impl MarketScreen {
	/// What says that an agent is in use, or the button that takes it.
	fn take(&self, listing: &Listing, cx: &App) -> AnyElement {
		let theme = cx.theme();
		if listing.added {
			return div()
				.flex_none()
				.flex()
				.items_center()
				.gap(px(5.))
				.text_px(12.)
				.text_color(theme.text_3)
				.child(icon(IconName::Check).size(12.))
				.child(words::you_have_it(cx))
				.into_any_element();
		}
		let (state, key) = (self.state.clone(), listing.key.clone());
		pill(
			SharedString::from(format!("add-{}", listing.key)),
			words::add(cx),
			cx,
		)
		.on_click(move |_, _, cx| {
			cx.stop_propagation();
			state
				.read(cx)
				.send(Command::Agents(AgentRequest::Add(key.clone())));
		})
		.into_any_element()
	}

	fn item(&self, n: usize, listing: &Listing, first: bool, cx: &Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let key = listing.key.clone();
		div()
			.id(("listing", n))
			.role(Role::Button)
			.aria_label(SharedString::from(words::name(&listing.title, cx)))
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(13.))
			.h(px(if first { 72. } else { 73. }))
			.when(!first, |item| item.border_t_1().border_color(theme.line_1))
			.on_click(cx.listener(move |screen, _, _, cx| screen.open_listing(&key, cx)))
			.child(look::face(("listing-face", n), listing.face, 44.))
			.child(
				div()
					.flex_1()
					.min_w_0()
					.child(
						div()
							.truncate()
							.type_size(14., 19.)
							.weight(600.)
							.child(words::name(&listing.title, cx)),
					)
					.child(
						div()
							.mt(px(1.))
							.line_clamp(2)
							.line_height(px(17.))
							.text_color(theme.text_2)
							.child(no_orphan(words::line(&listing.title, cx))),
					),
			)
			.child(self.take(listing, cx))
			.into_any_element()
	}

	fn section(
		&self,
		section: Section,
		listings: &[(usize, Arc<Listing>)],
		columns: usize,
		first: bool,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		let title = match section {
			Section::Unbroken => words::unbroken(cx),
			Section::Safe => words::safe(cx),
			Section::Pleasant => words::pleasant(cx),
		};
		let only = self.only == Some(section);
		let see = div()
			.id(("see-all", section as usize))
			.role(Role::Button)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(5.))
			.text_color(theme.text_2)
			.hover(|style| style.text_color(theme.text_1))
			.on_click(cx.listener(move |screen, _, _, cx| {
				screen.only = (!only).then_some(section);
				cx.notify();
			}))
			.child(if only {
				words::see_fewer(cx)
			} else {
				words::see_all(cx)
			})
			.child(icon(IconName::ChevronRight).size(11.));
		let rows = listings.chunks(columns).enumerate().map(|(row, chunk)| {
			div()
				.flex()
				.gap(px(36.))
				.children(chunk.iter().map(|(n, listing)| {
					div()
						.flex_1()
						.min_w_0()
						.child(self.item(*n, listing, row == 0, cx))
				}))
				.children((chunk.len()..columns).map(|_| div().flex_1().min_w_0()))
		});
		div()
			.mt(px(if first { 26. } else { 22. }))
			.child(
				div()
					.flex()
					.items_center()
					.justify_between()
					.h(px(28.))
					.mb(px(2.))
					.child(div().type_size(16., 22.).weight(600.).child(title))
					.child(see),
			)
			.children(rows)
			.into_any_element()
	}

	/// The card that leads to the agents the person already has.
	fn yours_card(&self, agents: &Agents, cx: &Context<Self>) -> Option<AnyElement> {
		if agents.installed.is_empty() {
			return None;
		}
		let theme = cx.theme();
		let mut names: Vec<String> = agents.found.iter().map(|f| plain(&f.name)).collect();
		names.sort();
		names.dedup();
		let has = |machine| agents.found.iter().any(|found| found.machine == machine);
		let line = match (has(Machine::Mac), has(Machine::Pc)) {
			(true, true) => Some(words::on_mac_and_pc(cx)),
			(true, false) => Some(words::on_mac(cx)),
			(false, true) => Some(words::on_pc(cx)),
			(false, false) => None,
		};
		let title = if names.is_empty() {
			words::yours_already(cx).to_owned()
		} else {
			words::you_have(names.len(), cx)
		};
		let go = self.go(Screen::Market(MarketPage::Yours));
		let marks = div().flex().gap(px(9.)).children(
			agents
				.installed
				.iter()
				.map(|installed| agent_mark(look::mark(installed.tool), 17., false, cx)),
		);
		Some(
			side_card("yours", marks, title, line, theme)
				.on_click(move |_, _, cx| go(cx))
				.into_any_element(),
		)
	}

	fn helper_card(&self, agents: &Agents, cx: &Context<Self>) -> Option<AnyElement> {
		if !agents.helper_makes {
			return None;
		}
		let state = self.state.read(cx);
		let bot = state.world.bot(state.helper()?)?;
		let face = div().child(look::bot(bot, 20., true));
		let state = self.state.clone();
		Some(
			side_card(
				"helper",
				face,
				words::not_here(cx).to_owned(),
				Some(words::tell_helper(cx)),
				cx.theme(),
			)
			.on_click(move |_, _, cx| state.update(cx, |state, cx| state.make_agent(None, cx)))
			.into_any_element(),
		)
	}

	/// What is on top of the market while nothing is searched.
	fn head(
		&self,
		agents: &Agents,
		inside: f32,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Option<AnyElement> {
		let narrow = inside < 760.;
		let banner = agents.spotlight.as_ref().and_then(|spotlight| {
			let listing = agents
				.market
				.iter()
				.find(|listing| listing.key == spotlight.listing)?;
			let never_again = self.never_again(&listing.key, window, cx);
			let (missed, over_words) = self.what_got_away(&spotlight.missed, window, cx);
			let theme = cx.theme();
			let key = listing.key.clone();
			let name = words::name(&listing.title, cx);
			let from = words::name(&spotlight.from, cx);
			let promise = spotlight.promise.clone();
			let promise = promise.unwrap_or_else(|| words::is_for_that(&listing.title, cx));
			let tint = gpui::Hsla::from(gpui::rgb(listing.face.color)).opacity(0.15);
			Some(
				div()
					.id("banner")
					.group(BANNER)
					.relative()
					.overflow_hidden()
					.flex_1()
					.min_w_0()
					.h(px(212.))
					.flex()
					.flex_col()
					.items_start()
					.px(px(26.))
					.py(px(22.))
					.rounded(px(18.))
					.bg(tint)
					// Where it would sit on the words, there is no bot.
					.when(inside >= 660., |banner| {
						banner.child(
							div()
								.absolute()
								.right(px(26.))
								.bottom(px(-66.))
								.child(look::face("spotlight", listing.face, 236.)),
						)
					})
					.child(
						div()
							.flex()
							.items_center()
							.gap(px(7.))
							.text_color(theme.text_2)
							.child(tile(look::tile(spotlight.look), 18.))
							.child(words::for_project(&spotlight.project, cx)),
					)
					.child(
						div()
							.mt(px(12.))
							// Narrow enough for its two lines to come out even.
							.max_w(px(290.))
							.type_size(24., 30.)
							.weight(600.)
							.letter_spacing(-0.01)
							.line_clamp(2)
							.child(words::missed(&from, spotlight.missed.len(), cx)),
					)
					.child(
						div()
							.id("got-away")
							.relative()
							.mt(px(6.))
							.max_w(px(440.))
							.type_size(14., 20.)
							.text_color(theme.text_2)
							.line_clamp(2)
							.on_hover(over_words)
							.child(format!(
								"{} {promise}",
								words::found_by(&spotlight.missed, cx)
							)),
					)
					.children(missed)
					.child(never_again)
					.child(
						div().relative().mt_auto().child(
							button("try", words::try_it(&name, cx))
								.kind(ButtonKind::Main)
								.height(32.)
								.padding(13.)
								.on_click(cx.listener(move |screen, _, _, cx| {
									screen.open_listing(&key, cx);
									screen.ask_to_try(cx);
								})),
						),
					),
			)
		});
		let mut cards: Vec<AnyElement> = Vec::new();
		cards.extend(self.yours_card(agents, cx));
		cards.extend(self.helper_card(agents, cx));
		let cards = cards.into_iter().map(|card| {
			div()
				.flex_1()
				.min_w_0()
				.min_h_0()
				.flex()
				.flex_col()
				.child(card)
		});
		match banner {
			Some(banner) if !narrow => Some(
				div()
					.flex()
					.gap(px(14.))
					.child(banner)
					.child(
						div()
							.w(px(312.))
							.flex_none()
							.h(px(212.))
							.flex()
							.flex_col()
							.gap(px(14.))
							.children(cards),
					)
					.into_any_element(),
			),
			banner => {
				let cards = div().flex().gap(px(14.)).h(px(99.)).children(cards);
				let alone = agents.installed.is_empty() && !agents.helper_makes;
				(banner.is_some() || !alone).then(|| {
					div()
						.flex()
						.flex_col()
						.gap(px(14.))
						.children(banner.map(|banner| div().flex().child(banner)))
						.when(!alone, |head| head.child(cards))
						.into_any_element()
				})
			}
		}
	}

	pub(super) fn front(
		&self,
		width: f32,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let agents = self.state.read(cx).agents.clone();
		let inside = (width - 64.).min(1060.);
		let columns = if inside >= 880. {
			3
		} else if inside >= 580. {
			2
		} else {
			1
		};
		let search = self.search_box(words::worries(cx), true, cx);
		let searching = !self.query.is_empty();
		let head = (!searching && self.only.is_none())
			.then(|| self.head(&agents, inside, window, cx))
			.flatten();
		let mut sections = Vec::new();
		for section in [Section::Unbroken, Section::Safe, Section::Pleasant] {
			let listings: Vec<(usize, Arc<Listing>)> = agents
				.market
				.iter()
				.enumerate()
				.filter(|(_, listing)| listing.section == section)
				.filter(|(_, listing)| {
					let title = &listing.title;
					matches(
						&self.query,
						&[
							&words::name(title, cx),
							&words::summary(title, cx),
							&words::line(title, cx),
							&words::pitch(title, cx),
						],
					)
				})
				.map(|(n, listing)| (n, listing.clone()))
				.collect();
			if listings.is_empty() || self.only.is_some_and(|only| only != section) {
				continue;
			}
			let first = sections.is_empty();
			sections.push(self.section(section, &listings, columns, first, cx));
		}
		let theme = cx.theme();
		let nothing = (sections.is_empty() && searching).then(|| {
			div()
				.mt(px(26.))
				.text_color(theme.text_3)
				.child(words::nothing_matches(cx))
		});
		scroll("market")
			.pt(px(22.))
			.pb(px(10.))
			.child(
				column(1060.)
					.child(search.mb(px(16.)))
					.children(head)
					.children(sections)
					.children(nothing),
			)
			.into_any_element()
	}
}

/// One of the cards beside the banner.
fn side_card(
	id: &'static str,
	picture: Div,
	title: String,
	line: Option<&'static str>,
	theme: &astreo_ui::Theme,
) -> Stateful<Div> {
	let over = theme.raised;
	div()
		.id(id)
		.role(Role::Button)
		.tab_index(0)
		.flex_1()
		.w_full()
		.min_h_0()
		.flex()
		.items_center()
		.gap(px(12.))
		.pl(px(21.))
		.pr(px(15.))
		.rounded(px(18.))
		.bg(theme.card)
		.border_1()
		.border_color(theme.line_1)
		.hover(move |style| style.bg(over))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.child(picture.flex().items_center())
				.child(
					div()
						.mt(px(9.))
						.truncate()
						.type_size(15., 20.)
						.weight(600.)
						.child(title),
				)
				.children(line.map(|line| {
					div()
						.mt(px(2.))
						.truncate()
						.line_height(px(17.))
						.text_color(theme.text_2)
						.child(line)
				})),
		)
		.child(icon(IconName::ChevronRight).size(14.).color(theme.text_3))
}

fn pill(id: SharedString, label: &'static str, cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	div()
		.id(id)
		.role(Role::Button)
		.tab_index(0)
		.flex_none()
		.flex()
		.items_center()
		.h(px(28.))
		.px(px(12.))
		.rounded(px(14.))
		.bg(theme.fill_2)
		.weight(500.)
		.whitespace_nowrap()
		.hover(|style| style.bg(theme.fill_3))
		.child(label)
}

/// The text with its last two words kept together, so that none is left alone on a line.
fn no_orphan(mut text: String) -> String {
	if text.split(' ').count() > 3
		&& let Some(at) = text.rfind(' ')
	{
		text.replace_range(at..=at, "\u{a0}");
	}
	text
}
