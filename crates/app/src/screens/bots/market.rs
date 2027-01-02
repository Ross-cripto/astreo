//! Agents to add: made for Astreo, or already in the person's computers.

use std::sync::Arc;

use astreo_engine::{
	Agent, AgentRequest, Agents, Command, Found, Listing, Machine, Section, Side, Touch, compare,
};
use astreo_ui::{
	ActiveTheme, ButtonKind, IconName, SearchField, Searched, TextExt, agent_mark, button, card,
	icon, icon_button, pane, segmented, tile,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, KeyDownEvent, Render, Role,
	SharedString, Stateful, Subscription, Window, div, prelude::*, px, white,
};

use super::agents::machine_name;
use crate::{
	AppState,
	chrome::{panes, top_bar},
	look,
	state::{Changed, MarketPage, Screen},
	text::{agents as words, common},
};

/// The sidebar and the edges of the window, which the main area does not have.
const AROUND: f32 = 264.;
/// How much of a long file is drawn.
const MOST_LINES: usize = 400;

pub struct MarketScreen {
	page: MarketPage,
	state: Entity<AppState>,
	search: Entity<SearchField>,
	query: String,
	/// The agent of the market being looked at.
	open: Option<String>,
	/// The only section being looked at.
	only: Option<Section>,
	/// The name of the found agent whose row is open.
	expanded: Option<String>,
	instructions: bool,
	differences: bool,
	machine: Option<Machine>,
	/// The tools the person switched off before bringing their agents.
	left_out: Vec<Agent>,
	focus: FocusHandle,
	/// Whether the question already took the keys.
	asked: bool,
	_changes: [Subscription; 2],
}

impl MarketScreen {
	pub fn new(
		page: MarketPage,
		state: Entity<AppState>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		state.read(cx).send(Command::Agents(AgentRequest::Open));
		let changes = cx.subscribe(&state, |_, _, change, cx| {
			if matches!(
				change,
				Changed::Agents
					| Changed::World
					| Changed::Time
					| Changed::Settings
					| Changed::Layout
			) {
				cx.notify();
			}
		});
		let search = cx.new(SearchField::new);
		let typed = cx.subscribe(&search, |screen, _, Searched(text), cx| {
			screen.query = folded(text);
			cx.notify();
		});
		Self {
			page,
			state,
			search,
			query: String::new(),
			open: None,
			only: None,
			expanded: None,
			instructions: false,
			differences: false,
			machine: None,
			left_out: Vec::new(),
			focus: cx.focus_handle(),
			asked: false,
			_changes: [changes, typed],
		}
	}

	/// Shows all about one agent of the market.
	pub fn open_listing(&mut self, key: &str, cx: &mut Context<Self>) {
		self.open = Some(key.into());
		self.instructions = false;
		cx.notify();
	}

	/// Opens the row of a found agent, or closes it.
	pub fn expand(&mut self, name: &str, cx: &mut Context<Self>) {
		self.expanded = (self.expanded.as_deref() != Some(name)).then(|| name.into());
		(self.instructions, self.differences) = (false, false);
		cx.notify();
	}

	fn go(&self, screen: Screen) -> impl Fn(&mut App) + 'static {
		let state = self.state.clone();
		move |cx: &mut App| state.update(cx, |state, cx| state.open(screen, cx))
	}

	fn search_box(&self, placeholder: &'static str, big: bool, cx: &mut Context<Self>) -> Div {
		self.search
			.update(cx, |search, _| search.set_placeholder(placeholder));
		let theme = cx.theme();
		let field = self.search.clone();
		div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(11.))
			.h(px(if big { 44. } else { 40. }))
			// The border is inside the box, so the padding gives its pixel back.
			.px(px(if big { 14. } else { 13. }))
			.rounded(px(if big { 12. } else { 11. }))
			.bg(theme.fill_1)
			.border_1()
			.border_color(theme.line_2)
			.text_color(theme.text_1)
			.type_size(if big { 15. } else { 14. }, if big { 22. } else { 20. })
			.on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
				field.focus_handle(cx).focus(window, cx);
				window.prevent_default();
			})
			.child(
				icon(IconName::Search)
					.size(if big { 16. } else { 15. })
					.color(theme.text_3),
			)
			.child(self.search.clone())
	}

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
		let mut names: Vec<String> = agents.found.iter().map(|f| folded(&f.name)).collect();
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
	fn head(&self, agents: &Agents, inside: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
		let narrow = inside < 760.;
		let banner = agents.spotlight.as_ref().and_then(|spotlight| {
			let listing = agents
				.market
				.iter()
				.find(|listing| listing.key == spotlight.listing)?;
			let theme = cx.theme();
			let key = listing.key.clone();
			let name = words::name(&listing.title, cx);
			let tint = gpui::Hsla::from(gpui::rgb(listing.face.color)).opacity(0.15);
			Some(
				div()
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
							.child(spotlight.headline.clone()),
					)
					.child(
						div()
							.relative()
							.mt(px(6.))
							.max_w(px(440.))
							.type_size(14., 20.)
							.text_color(theme.text_2)
							.child(spotlight.body.clone()),
					)
					.child(
						div().relative().mt_auto().child(
							button("try", words::try_it(&name, cx))
								.kind(ButtonKind::Main)
								.height(32.)
								.padding(13.)
								.on_click(cx.listener(move |screen, _, _, cx| {
									screen.open_listing(&key, cx)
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

	fn front(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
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
			.then(|| self.head(&agents, inside, cx))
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

	fn detail(&self, listing: &Listing, width: f32, cx: &mut Context<Self>) -> AnyElement {
		let agents = self.state.read(cx).agents.clone();
		let theme = cx.theme();
		let heading = |title: SharedString| {
			div()
				.flex()
				.items_center()
				.justify_between()
				.min_h(px(28.))
				.mt(px(28.))
				.mb(px(8.))
				.child(div().type_size(16., 22.).weight(600.).child(title))
		};
		let replaced = listing
			.instead_of
			.as_ref()
			.filter(|_| !listing.added)
			.and_then(|key| {
				agents
					.mine
					.iter()
					.find(|mine| mine.listing.as_ref() == Some(key))
			});
		let replace = replaced.map(|old| {
			let (state, old_id, with) = (self.state.clone(), old.id, listing.key.clone());
			button("replace", words::instead_of(&words::name_of(old, cx), cx))
				.height(32.)
				.on_click(move |_, _, cx| {
					state.read(cx).send(Command::Agents(AgentRequest::Replace {
						old: old_id,
						with: with.clone(),
					}));
				})
		});
		let mine = agents
			.mine
			.iter()
			.find(|mine| mine.listing.as_deref() == Some(listing.key.as_str()));
		let add = match mine {
			Some(mine) => {
				let (state, id) = (self.state.clone(), mine.id);
				button("remove", words::stop_using(cx))
					.height(32.)
					.on_click(move |_, _, cx| {
						state
							.read(cx)
							.send(Command::Agents(AgentRequest::Remove(id)));
					})
			}
			None => {
				let (state, key) = (self.state.clone(), listing.key.clone());
				button("add", words::add(cx))
					.kind(ButtonKind::Main)
					.height(32.)
					.on_click(move |_, _, cx| {
						state
							.read(cx)
							.send(Command::Agents(AgentRequest::Add(key.clone())));
					})
			}
		};
		let header = div()
			.flex()
			.when(width < 640., |header| header.flex_wrap())
			.items_center()
			.gap(px(22.))
			.child(look::face("detail", listing.face, 92.))
			.child(
				div()
					.flex_1()
					.min_w(px(220.))
					.child(
						div()
							.type_size(24., 30.)
							.weight(600.)
							.letter_spacing(-0.01)
							.child(words::name(&listing.title, cx)),
					)
					.child(
						div()
							.mt(px(3.))
							.type_size(14., 20.)
							.text_color(theme.text_2)
							.child(words::pitch(&listing.title, cx)),
					),
			)
			.child(div().flex().gap(px(8.)).children(replace).child(add));

		let trial = listing.trial.as_ref().map(|trial| {
			let cell = || {
				div()
					.w(px(104.))
					.flex_none()
					.flex()
					.items_center()
					.justify_center()
					.gap(px(8.))
			};
			let seen = |seen: bool| {
				cell().child(if seen {
					icon(IconName::Check)
						.size(17.)
						.stroke(1.6)
						.color(theme.ok)
						.into_any_element()
				} else {
					div()
						.w(px(10.))
						.h(px(1.5))
						.bg(theme.text_3)
						.into_any_element()
				})
			};
			let who = |n: usize, name: &str, face| {
				cell()
					.weight(500.)
					.child(look::face(("trial", n), face, 22.))
					.child(div().min_w_0().truncate().child(name.to_owned()))
			};
			let rows = trial.rows.iter().enumerate().map(|(n, row)| {
				let tint = gpui::Hsla::from(gpui::rgb(listing.face.color)).opacity(0.1);
				let first = n == 0 && !row.shots.is_empty();
				div()
					.border_t_1()
					.border_color(theme.line_1)
					.when(first, |block| block.bg(tint))
					.child(
						div()
							.flex()
							.items_center()
							.min_h(px(46.))
							.pl(px(18.))
							.pr(px(8.))
							.type_size(14., 20.)
							.when(first, |line| line.weight(500.))
							.child(div().flex_1().min_w_0().child(row.text.clone()))
							.child(seen(row.rival))
							.child(seen(row.found)),
					)
					.when(!row.shots.is_empty(), |block| {
						block.child(
							div()
								.flex()
								.flex_wrap()
								.gap(px(40.))
								.pt(px(4.))
								.px(px(18.))
								.pb(px(18.))
								.children(
									row.shots
										.iter()
										.map(|(title, note, whole)| shot(title, note, *whole, cx)),
								),
						)
					})
			});
			div()
				.child(
					heading(words::tried_on(&trial.task, cx).into()).child(
						// The market only has the one task tried.
						button("other-task", words::other_task(cx))
							.kind(ButtonKind::Bare)
							.height(28.)
							.icon(IconName::Reload),
					),
				)
				.child(
					card(cx)
						.rounded(px(14.))
						.overflow_hidden()
						.child(
							div()
								.flex()
								.items_center()
								.h(px(46.))
								.pl(px(18.))
								.pr(px(8.))
								.child(
									div()
										.flex_1()
										.text_color(theme.text_3)
										.child(words::failures_found(cx)),
								)
								.child(who(0, &trial.rival.0, trial.rival.1))
								.child(who(1, &words::name(&listing.title, cx), listing.face)),
						)
						.children(rows)
						.child(
							div()
								.flex()
								.items_center()
								.h(px(43.))
								.border_t_1()
								.border_color(theme.line_1)
								.pl(px(18.))
								.pr(px(8.))
								.text_color(theme.text_3)
								.tabular()
								.child(div().flex_1().child(words::time_taken(cx)))
								.child(cell().child(took(trial.rival_seconds.into(), cx)))
								.child(cell().child(took(trial.seconds.into(), cx))),
						),
				)
		});

		let touches = (!listing.touches.is_empty()).then(|| {
			let column = (width - 64.).min(760.);
			let touch_width = if width < 640. {
				column
			} else {
				(column - 24.) / 2.
			};
			let app: &App = cx;
			let lines = listing.touches.iter().map(move |touch| {
				let (may, says) = match touch {
					Touch::ReadsCode => (true, words::reads_code(app)),
					Touch::RunsTests => (true, words::runs_tests(app)),
					Touch::ChangesNothing => (false, words::changes_nothing(app)),
					Touch::StaysOffline => (false, words::stays_offline(app)),
				};
				div()
					.w(px(touch_width))
					.flex()
					.items_center()
					.gap(px(11.))
					.min_h(px(32.))
					.type_size(14., 20.)
					.child(
						icon(if may {
							IconName::Check
						} else {
							IconName::Close
						})
						.size(14.)
						.color(if may { theme.ok } else { theme.text_3 }),
					)
					.child(
						div()
							.min_w_0()
							.text_color(if may { theme.text_1 } else { theme.text_2 })
							.child(says),
					)
			});
			div()
				.child(heading(words::may_touch(cx).into()))
				.child(div().flex().flex_wrap().gap_x(px(24.)).children(lines))
		});

		let read = (!listing.manual.instructions.is_empty()).then(|| {
			let row = card(cx)
				.id("read")
				.role(Role::Button)
				.tab_index(0)
				.mt(px(22.))
				.h(px(48.))
				.px(px(16.))
				.flex()
				.items_center()
				.gap(px(12.))
				.hover(|style| style.bg(theme.raised))
				.on_click(cx.listener(|screen, _, _, cx| {
					screen.instructions = !screen.instructions;
					cx.notify();
				}))
				.child(icon(IconName::File).size(15.).color(theme.text_3))
				.child(div().weight(500.).child(words::read_instructions(cx)))
				.child(
					div()
						.ml_auto()
						.min_w_0()
						.truncate()
						.text_color(theme.text_3)
						.children(listing.byline.clone()),
				)
				.child(
					icon(if self.instructions {
						IconName::ChevronDown
					} else {
						IconName::ChevronRight
					})
					.size(12.)
					.color(theme.text_3),
				);
			div().child(row).when(self.instructions, |block| {
				block.child(div().mt(px(8.)).child(instructions(&listing.manual, cx)))
			})
		});

		scroll("detail")
			.pt(px(32.))
			.pb(px(28.))
			.child(
				column(760.)
					.child(header)
					.children(trial)
					.children(touches)
					.children(read),
			)
			.into_any_element()
	}

	/// Asks before reading the agents of the other tools.
	fn permission(
		&mut self,
		agents: &Agents,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		if !self.asked {
			self.asked = true;
			self.focus.focus(window, cx);
		}
		let theme = cx.theme();
		let chosen: Vec<Agent> = agents
			.installed
			.iter()
			.map(|installed| installed.tool)
			.filter(|tool| !self.left_out.contains(tool))
			.collect();
		let rows = agents.installed.iter().enumerate().map(|(n, installed)| {
			let tool = installed.tool;
			let on = !self.left_out.contains(&tool);
			div()
				.id(("source", n))
				.role(Role::Switch)
				.aria_label(tool_name(tool))
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(14.))
				.h(px(74.))
				.pl(px(16.))
				.pr(px(18.))
				.when(n > 0, |row| row.border_t_1().border_color(theme.line_1))
				.on_click(cx.listener(move |screen, _, _, cx| {
					match screen.left_out.iter().position(|&left| left == tool) {
						Some(at) => {
							screen.left_out.remove(at);
						}
						None => screen.left_out.push(tool),
					}
					cx.notify();
				}))
				.child(
					div()
						.size(px(40.))
						.flex_none()
						.flex()
						.items_center()
						.justify_center()
						.rounded(px(11.))
						.bg(theme.fill_2)
						.child(agent_mark(look::mark(tool), 20., !on, cx)),
				)
				.child(
					div()
						.flex_1()
						.min_w_0()
						.child(
							div()
								.type_size(15., 20.)
								.weight(550.)
								.child(tool_name(tool)),
						)
						.child(
							div()
								.truncate()
								.mono()
								.type_size(12.5, 18.)
								.text_color(theme.text_3)
								.child(installed.folder.clone()),
						),
				)
				.child(
					div()
						.w(px(30.))
						.h(px(18.))
						.flex_none()
						.flex()
						.items_center()
						.px(px(2.))
						.rounded_full()
						.bg(if on { theme.accent_fill } else { theme.fill_3 })
						.when(on, |switch| switch.justify_end())
						.child(div().size(px(14.)).rounded_full().bg(white())),
				)
		});
		let not_now = self.go(Screen::Agents);
		let bring = {
			let (state, chosen) = (self.state.clone(), chosen.clone());
			move |cx: &mut App| {
				if !chosen.is_empty() {
					state
						.read(cx)
						.send(Command::Agents(AgentRequest::Allow(chosen.clone())));
				}
			}
		};
		let enter = bring.clone();
		scroll("permission")
			.track_focus(&self.focus)
			.on_key_down(move |event: &KeyDownEvent, _, cx| {
				if event.keystroke.key == "enter" {
					enter(cx);
				}
			})
			.flex()
			.flex_col()
			.items_center()
			.child(
				column(560.)
					.my_auto()
					.flex_none()
					.flex()
					.flex_col()
					.items_center()
					.py(px(32.))
					.child(astreo_ui::bot(
						"helper",
						astreo_ui::BotShape::Ball,
						astreo_ui::BotColor::LAVENDER,
						52.,
					))
					.child(
						div()
							.mt(px(18.))
							.text_center()
							.type_size(28., 34.)
							.weight(600.)
							.letter_spacing(-0.02)
							.child(words::bring_them_question(cx)),
					)
					.child(
						div()
							.mt(px(6.))
							.type_size(15., 21.)
							.text_color(theme.text_2)
							.child(words::only_read(cx)),
					)
					.child(
						card(cx)
							.mt(px(26.))
							.w_full()
							.rounded(px(16.))
							.children(rows),
					)
					.child(
						div()
							.mt(px(30.))
							.flex()
							.gap(px(10.))
							.child(
								button("not-now", words::not_now(cx))
									.kind(ButtonKind::Bare)
									.height(40.)
									.on_click(move |_, _, cx| not_now(cx)),
							)
							.child(
								button("bring", words::bring_them(cx))
									.kind(ButtonKind::Main)
									.height(40.)
									.key("↵")
									.on_click(move |_, _, cx| bring(cx)),
							),
					),
			)
			.into_any_element()
	}

	fn yours(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
		let agents = self.state.read(cx).agents.clone();
		if !agents.installed.is_empty() && agents.installed.iter().all(|i| !i.allowed) {
			return self.permission(&agents, window, cx);
		}
		self.asked = false;
		let search = self.search_box(words::by_name(cx), false, cx);
		let theme = cx.theme();
		let has = |machine| agents.found.iter().any(|found| found.machine == machine);
		let filter = (has(Machine::Mac) && has(Machine::Pc)).then(|| {
			let screen = cx.entity();
			div().w(px(168.)).flex_none().mr(px(-9.)).child(segmented(
				"machine",
				words::which_machine(cx),
				[
					(None, words::everywhere(cx).into(), None),
					(Some(Machine::Mac), "Mac".into(), None),
					(Some(Machine::Pc), "PC".into(), None),
				],
				self.machine,
				move |machine, _, cx| {
					screen.update(cx, |screen, cx| {
						screen.machine = machine;
						cx.notify();
					})
				},
				cx,
			))
		});

		// One agent may be in several places: it is listed where it was first found.
		let mut agents_by_name: Vec<(String, Vec<Arc<Found>>)> = Vec::new();
		let mut ordered: Vec<&Arc<Found>> = agents.found.iter().collect();
		ordered.sort_by_key(|found| (found.project.as_ref().map(|p| p.0), found.tool as usize));
		for found in ordered {
			let name = folded(&found.name);
			match agents_by_name.iter_mut().find(|known| known.0 == name) {
				Some((_, places)) => places.push(found.clone()),
				None => agents_by_name.push((name, vec![found.clone()])),
			}
		}
		agents_by_name.retain(|(_, places)| {
			places.iter().any(|found| {
				self.machine.is_none_or(|machine| found.machine == machine)
					&& matches(&self.query, &[&found.name, &found.summary])
			})
		});

		let mut groups: Vec<(String, Vec<(usize, &Vec<Arc<Found>>)>)> = Vec::new();
		for (n, (_, places)) in agents_by_name.iter().enumerate() {
			let folder = &places[0].folder;
			match groups.iter_mut().find(|group| group.0 == *folder) {
				Some((_, rows)) => rows.push((n, places)),
				None => groups.push((folder.clone(), vec![(n, places)])),
			}
		}
		let sections: Vec<AnyElement> = groups
			.iter()
			.map(|(folder, rows)| {
				let first = &rows[0].1[0];
				let (picture, title) = match &first.project {
					Some((_, name, look)) => (
						tile(look::tile(*look), 18.).into_any_element(),
						name.clone(),
					),
					None => (
						agent_mark(look::mark(first.tool), 16., false, cx).into_any_element(),
						tool_name(first.tool).to_owned(),
					),
				};
				let count = rows.len().to_string();
				let rows: Vec<AnyElement> = rows
					.iter()
					.enumerate()
					.map(|(at, (n, places))| self.row(*n, places, at == 0, cx))
					.collect();
				div()
					.mt(px(15.))
					.child(
						group_header(picture, title, folder, theme).child(
							div()
								.ml_auto()
								.text_color(theme.text_3)
								.tabular()
								.child(count),
						),
					)
					.child(card(cx).rounded(px(14.)).overflow_hidden().children(rows))
					.into_any_element()
			})
			.collect();

		// Tools that appeared after the person answered, or were left out.
		let closed = agents
			.installed
			.iter()
			.filter(|installed| !installed.allowed)
			.map(|installed| {
				let mut allowed: Vec<Agent> = agents
					.installed
					.iter()
					.filter(|known| known.allowed)
					.map(|known| known.tool)
					.collect();
				allowed.push(installed.tool);
				let state = self.state.clone();
				group_header(
					agent_mark(look::mark(installed.tool), 16., false, cx).into_any_element(),
					tool_name(installed.tool).to_owned(),
					&installed.folder,
					theme,
				)
				.mt(px(15.))
				.child(
					div().ml_auto().child(
						button(
							("bring-one", installed.tool as usize),
							words::bring_them(cx),
						)
						.on_click(move |_, _, cx| {
							state
								.read(cx)
								.send(Command::Agents(AgentRequest::Allow(allowed.clone())));
						}),
					),
				)
			});

		let note: Option<SharedString> = if agents.installed.is_empty() {
			(!agents.looking).then(|| words::no_tools(cx).into())
		} else if !sections.is_empty() {
			None
		} else if agents.looking {
			Some(words::looking(cx).into())
		} else if !agents.found.is_empty() {
			Some(words::nothing_matches(cx).into())
		} else {
			Some(words::none_there(cx).into())
		};
		let unread = (agents.skipped > 0).then(|| {
			div()
				.mt(px(15.))
				.px(px(2.))
				.text_color(theme.text_3)
				.child(words::files_unread(agents.skipped, cx))
		});
		scroll("yours")
			.pt(px(22.))
			.pb(px(24.))
			.child(
				column(928.)
					.child(search.children(filter))
					.children(sections)
					.children(closed)
					.children(note.map(|note| {
						div()
							.mt(px(26.))
							.px(px(2.))
							.text_color(theme.text_3)
							.child(note)
					}))
					.children(unread),
			)
			.into_any_element()
	}

	fn row(&self, n: usize, places: &[Arc<Found>], first: bool, cx: &Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let now = self.state.read(cx).now;
		let found = &places[0];
		let used = places.iter().any(|found| found.in_use);
		let name = folded(&found.name);
		let open = self.expanded.as_ref().is_some_and(|e| folded(e) == name);
		let newest = places
			.iter()
			.max_by_key(|found| found.modified)
			.unwrap_or(found);
		let state = self.state.clone();
		let path = newest.path.clone();
		let add = move |cx: &mut App| {
			state
				.read(cx)
				.send(Command::Agents(AgentRequest::AddFound(path.clone())));
		};
		let date = |found: &Found| {
			div()
				.w(px(48.))
				.flex_none()
				.flex()
				.justify_end()
				.whitespace_nowrap()
				.text_px(12.)
				.text_color(theme.text_3)
				.children(found.modified.map(|at| words::changed(at, now, cx)))
		};
		let machine = |found: &Found| {
			div()
				.w(px(56.))
				.flex_none()
				.child(machine_name(found.machine, cx))
		};
		let act = div().w(px(66.)).flex_none().flex().justify_end();
		let act = if used {
			act.items_center()
				.gap(px(5.))
				.whitespace_nowrap()
				.text_px(12.)
				.text_color(theme.text_3)
				.child(icon(IconName::Check).size(12.))
				.child(words::in_use(cx))
		} else if open {
			act
		} else {
			let add = add.clone();
			act.child(
				button(("use", n), words::use_it(cx)).on_click(move |_, _, cx| {
					cx.stop_propagation();
					add(cx);
				}),
			)
		};
		let title = found.name.clone();
		let line = div()
			.id(("found", n))
			.role(Role::Button)
			.aria_label(SharedString::from(found.name.clone()))
			.aria_expanded(open)
			.tab_index(0)
			.flex()
			.items_center()
			.gap(px(13.))
			.h(px(46.))
			.pl(px(16.))
			.pr(px(12.))
			.on_click(cx.listener(move |screen, _, _, cx| screen.expand(&title, cx)))
			.child(look::face(("found-face", n), found.face, 30.))
			.child(
				div()
					.max_w(px(260.))
					.truncate()
					.type_size(14., 20.)
					.weight(600.)
					.child(found.name.clone()),
			)
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.text_color(theme.text_2)
					.child(found.summary.clone()),
			)
			.when(!open, |line| line.child(machine(found)).child(date(found)))
			.when(!open, |line| line.child(act));

		let body = open.then(|| {
			let several = places.len() > 1;
			let lines = places.iter().map(|found| {
				div()
					.flex()
					.items_center()
					.gap(px(9.))
					.h(px(30.))
					.child(agent_mark(look::mark(found.tool), 13., false, cx))
					.child(
						div()
							.flex_1()
							.min_w_0()
							.truncate()
							.mono()
							.text_px(12.5)
							.child(found.shown.clone()),
					)
					.child(machine(found))
					.child(date(found).ml(px(4.)).mr(px(75.)))
			});
			let use_one = (!used).then(|| {
				let label = if several {
					words::use_newest(cx)
				} else {
					words::use_it(cx)
				};
				button("use-open", label)
					.kind(ButtonKind::Main)
					.height(28.)
					.on_click(move |_, _, cx| add(cx))
			});
			let toggle = |differences: bool| {
				cx.listener(move |screen, _, _, cx| {
					let was = if differences {
						screen.differences
					} else {
						screen.instructions
					};
					screen.differences = differences && !was;
					screen.instructions = !differences && !was;
					cx.notify();
				})
			};
			div()
				.pl(px(59.))
				.pr(px(16.))
				.pb(px(14.))
				.when(several, |body| {
					body.child(
						div()
							.type_size(12., 18.)
							.text_color(theme.text_3)
							.child(words::in_places(places.len(), cx)),
					)
				})
				.children(lines)
				.child(
					div()
						.flex()
						.flex_wrap()
						.gap(px(8.))
						.mt(px(12.))
						.children(use_one)
						.when(several, |buttons| {
							buttons.child(
								button("differences", words::see_differences(cx))
									.height(28.)
									.on_click(toggle(true)),
							)
						})
						.child(
							button("instructions", words::read_instructions(cx))
								.height(28.)
								.on_click(toggle(false)),
						),
				)
				.when(self.instructions, |body| {
					body.child(div().mt(px(10.)).child(instructions(&newest.manual, cx)))
				})
				.when(self.differences && several, |body| {
					body.child(div().mt(px(10.)).child(differences(places, cx)))
				})
		});
		div()
			.when(!first, |row| row.border_t_1().border_color(theme.line_1))
			.when(open, |row| row.bg(theme.fill_1))
			.child(line)
			.children(body)
			.into_any_element()
	}

	/// Where the person is, over the screen.
	fn crumbs(&self, here: Option<String>, cx: &mut Context<Self>) -> Vec<AnyElement> {
		let market = words::marketplace(cx);
		let Some(here) = here else {
			return vec![
				div()
					.ml(px(6.))
					.weight(600.)
					.child(market)
					.into_any_element(),
			];
		};
		let theme = cx.theme();
		let back = div()
			.id("back")
			.role(Role::Link)
			.tab_index(0)
			.ml(px(6.))
			.flex_none()
			.text_color(theme.text_2)
			.hover(|style| style.text_color(theme.text_1))
			.on_click(cx.listener(|screen, _, _, cx| {
				screen.open = None;
				if screen.page == MarketPage::Yours {
					(screen.go(Screen::Market(MarketPage::Front)))(cx);
				}
				cx.notify();
			}))
			.child(market);
		vec![
			back.into_any_element(),
			div().text_color(theme.text_3).child("/").into_any_element(),
			div()
				.min_w_0()
				.truncate()
				.weight(600.)
				.child(here)
				.into_any_element(),
		]
	}
}

impl Render for MarketScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let state = self.state.read(cx);
		let agents = state.agents.clone();
		let around = if state.sidebar_open { AROUND } else { 8. };
		let width = f32::from(window.viewport_size().width) - around;
		let listing = self
			.open
			.as_ref()
			.and_then(|key| agents.market.iter().find(|listing| listing.key == *key));
		let (here, body) = match (self.page, listing) {
			_ if !agents.ready => (None, None),
			(_, Some(listing)) => (
				Some(words::name(&listing.title, cx)),
				Some(self.detail(listing, width, cx)),
			),
			(MarketPage::Front, None) => (None, Some(self.front(width, cx))),
			(MarketPage::Yours, None) => (
				Some(words::you_had(cx).to_owned()),
				Some(self.yours(window, cx)),
			),
		};
		let again = (self.page == MarketPage::Yours
			&& listing.is_none()
			&& agents.installed.iter().any(|installed| installed.allowed))
		.then(|| {
			let state = self.state.clone();
			icon_button("look-again", IconName::Reload, words::look_again(cx))
				.hint(astreo_ui::HintSide::Below, astreo_ui::HintAlign::Right)
				.on_click(move |_, _, cx| {
					state.read(cx).send(Command::Agents(AgentRequest::Look));
				})
		});
		let mut bar = top_bar(&self.state).children(self.crumbs(here, cx));
		if let Some(again) = again {
			bar = bar.action(again);
		}
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(bar)
			.child(panes().child(pane(false, cx).flex_1().children(body)))
	}
}

/// The part of a screen that scrolls.
fn scroll(id: &'static str) -> Stateful<Div> {
	div()
		.id(id)
		.flex_1()
		.min_h_0()
		.overflow_y_scroll()
		.px(px(32.))
}

fn column(width: f32) -> Div {
	div().w_full().max_w(px(width)).mx_auto()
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

/// A printed sheet that shows what came out, with its two lines under it.
fn shot(title: &str, note: &str, whole: bool, cx: &App) -> Div {
	let theme = cx.theme();
	let line = |share: f32| {
		div()
			.h(px(2.))
			.w(gpui::relative(share))
			.bg(theme.ink.opacity(0.6))
	};
	let picture = div().h(px(34.)).w_full().rounded(px(2.));
	let picture = if whole {
		picture.bg(gpui::linear_gradient(
			160.,
			gpui::linear_color_stop(gpui::rgb(0xd9a06a), 0.),
			gpui::linear_color_stop(gpui::rgb(0xa65f3a), 1.),
		))
	} else {
		picture
			.border(px(1.5))
			.border_dashed()
			.border_color(gpui::rgb(0xb46f00))
	};
	div()
		.flex()
		.items_center()
		.gap(px(12.))
		.child(
			div()
				.w(px(78.))
				.h(px(98.))
				.flex_none()
				.p(px(9.))
				.flex()
				.flex_col()
				.gap(px(5.))
				.rounded(px(4.))
				.bg(theme.paper)
				.child(
					div()
						.h(px(4.))
						.w(gpui::relative(0.62))
						.bg(gpui::rgb(0x9a9aa3)),
				)
				.child(picture)
				.children([1., 0.92, 0.97, 0.7].map(line)),
		)
		.child(
			div()
				.type_size(13., 18.)
				.weight(400.)
				.text_color(theme.text_2)
				.child(
					div()
						.weight(500.)
						.text_color(theme.text_1)
						.child(title.to_owned()),
				)
				.child(note.to_owned()),
		)
}

fn group_header(picture: AnyElement, title: String, folder: &str, theme: &astreo_ui::Theme) -> Div {
	div()
		.flex()
		.items_center()
		.gap(px(9.))
		.h(px(32.))
		.px(px(2.))
		.child(picture)
		.child(
			div()
				.type_size(14., 20.)
				.weight(600.)
				.whitespace_nowrap()
				.child(title),
		)
		.child(
			div()
				.min_w_0()
				.truncate()
				.mono()
				.text_px(12.5)
				.text_color(theme.text_3)
				.child(folder.to_owned()),
		)
}

/// A box of text of a file, which is shown as it is.
fn file_box(id: &'static str, cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	div()
		.id(id)
		.max_h(px(280.))
		.overflow_y_scroll()
		.p(px(12.))
		.rounded(px(8.))
		.bg(theme.pane)
		.border_1()
		.border_color(theme.line_1)
		.mono()
		.type_size(12., 18.)
		.weight(400.)
}

/// What an agent is told, and what it asks for.
fn instructions(manual: &astreo_engine::Manual, cx: &App) -> Div {
	let theme = cx.theme();
	let tools = manual
		.tools
		.as_ref()
		.filter(|tools| !tools.is_empty())
		.map(|tools| words::asks_to_use(&tools.join(", "), cx));
	let model = manual
		.model
		.as_ref()
		.map(|model| words::asks_for_model(model, cx));
	let shown: Vec<&str> = manual.instructions.lines().take(MOST_LINES).collect();
	let mut shown = shown.join("\n");
	if manual.instructions.lines().count() > MOST_LINES {
		shown.push_str("\n…");
	}
	div()
		.flex()
		.flex_col()
		.gap(px(6.))
		.children(
			[tools, model]
				.into_iter()
				.flatten()
				.map(|asks| div().text_color(theme.text_3).child(asks)),
		)
		.child(file_box("instructions", cx).child(shown))
}

/// What changes from the oldest place to the newest.
fn differences(places: &[Arc<Found>], cx: &App) -> Stateful<Div> {
	let theme = cx.theme();
	let mut by_age: Vec<&Arc<Found>> = places.iter().collect();
	by_age.sort_by_key(|found| found.modified);
	let (old, new) = (by_age[0], by_age[by_age.len() - 1]);
	let whole = |found: &Found| {
		let manual = &found.manual;
		[
			found.summary.as_str(),
			&manual
				.model
				.as_deref()
				.map_or(String::new(), |model| words::asks_for_model(model, cx)),
			&manual.tools.as_ref().map_or(String::new(), |tools| {
				words::asks_to_use(&tools.join(", "), cx)
			}),
			&manual.instructions,
		]
		.join("\n")
	};
	let (before, after) = (whole(old), whole(new));
	let compared = compare(&before, &after);
	if compared.iter().all(|(side, _)| *side == Side::Both) {
		return file_box("differences-box", cx)
			.text_color(theme.text_3)
			.child(words::same_in_both(cx));
	}
	let lines = compared.into_iter().take(MOST_LINES).map(|(side, line)| {
		let (sign, ground) = match side {
			Side::Both => (" ", None),
			Side::Before => ("−", Some(theme.bad_line)),
			Side::After => ("+", Some(theme.ok_line)),
		};
		div()
			.flex()
			.gap(px(8.))
			.when_some(ground, |row, ground| row.bg(ground))
			.child(div().flex_none().w(px(8.)).child(sign))
			.child(div().min_w_0().child(line.to_owned()))
	});
	file_box("differences-box", cx).children(lines)
}

fn tool_name(tool: Agent) -> &'static str {
	match tool {
		Agent::Claude => "Claude Code",
		other => look::agent_name(other),
	}
}

/// How long a short run took, to the second.
fn took(seconds: u64, cx: &App) -> String {
	let rest = seconds % 60;
	if (60..3600).contains(&seconds) && rest > 0 {
		format!("{} {rest} s", common::lasted(seconds, cx))
	} else {
		common::lasted(seconds, cx)
	}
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

/// A text as it is searched: without capitals or accents.
fn folded(text: &str) -> String {
	text.to_lowercase()
		.chars()
		.map(|c| match c {
			'á' => 'a',
			'é' => 'e',
			'í' => 'i',
			'ó' => 'o',
			'ú' | 'ü' => 'u',
			other => other,
		})
		.collect()
}

/// Whether every word of the query is somewhere in the texts.
fn matches(query: &str, texts: &[&str]) -> bool {
	let all = folded(&texts.join(" "));
	query.split_whitespace().all(|word| all.contains(word))
}
