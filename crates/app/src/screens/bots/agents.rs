//! The agents that check the work of a task.

use std::time::Duration;

use astreo_engine::{
	AgentRequest, Command, Finding, FindingStatus, Listing, Machine, Source, Specialist,
	SpecialistId, When,
};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, TextExt, agent_mark, button, card,
	hint, icon, menu, menu_item, pane, sheen, tile,
};
use gpui::{
	Animation, AnimationExt, AnyElement, App, Context, Entity, Render, Role, Subscription, Window,
	div, ease_out_quint, prelude::*, px,
};

use crate::{
	AppState,
	chrome::{panes, top_bar},
	look,
	state::{Changed, MarketPage, Screen},
	text::{self, agents as words, common},
};

/// The sidebar and the edges of the window, which the main area does not have.
const AROUND: f32 = 264.;

pub struct AgentsScreen {
	state: Entity<AppState>,
	/// Which of the three faces of the empty screen the person is over.
	chosen: usize,
	_changes: Subscription,
}

impl AgentsScreen {
	pub fn new(state: Entity<AppState>, _: &mut Window, cx: &mut Context<Self>) -> Self {
		state.read(cx).send(Command::Agents(AgentRequest::Open));
		let changes = cx.subscribe(&state, |_, _, change, cx| {
			if matches!(
				change,
				Changed::Agents | Changed::Time | Changed::Settings | Changed::Layout
			) {
				cx.notify();
			}
		});
		Self {
			state,
			chosen: 0,
			_changes: changes,
		}
	}

	fn go(&self, screen: Screen) -> impl Fn(&mut App) + 'static {
		let state = self.state.clone();
		move |cx: &mut App| state.update(cx, |state, cx| state.open(screen, cx))
	}

	fn card(&self, agent: &Specialist, cx: &Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let now = self.state.read(cx).now;
		let id = agent.id.0 as u64;
		let (find, state) = (
			self.go(Screen::Market(MarketPage::Front)),
			self.state.clone(),
		);
		let remove: SpecialistId = agent.id;
		let swap = div()
			.id(("swap", id))
			.tab_index(0)
			.size(px(30.))
			.flex()
			.items_center()
			.justify_center()
			.rounded(px(7.))
			.hover(|style| style.bg(theme.fill_1))
			.child(icon(IconName::Swap).size(15.).color(theme.text_3));
		let app = self.state.read(cx);
		let helper = app.helper().and_then(|bot| app.world.bot(bot));
		let changes = agent.source == Source::Made && app.agents.helper_makes && helper.is_some();
		let change = changes.then(|| {
			let (state, agent) = (self.state.clone(), agent.clone());
			menu_item(words::change_by_talking(cx), move |_, cx| {
				state.update(cx, |state, cx| state.make_agent(Some(&agent), cx));
			})
		});
		let menu = menu(("swap-menu", id), words::swap(cx), swap)
			.place(HintSide::Below, HintAlign::Right)
			.item(menu_item(words::find_another(cx), move |_, cx| find(cx)))
			.items(change)
			.item(
				menu_item(words::stop_using(cx), move |_, cx| {
					state
						.read(cx)
						.send(Command::Agents(AgentRequest::Remove(remove)));
				})
				.danger(),
			);
		let second = match &agent.doing {
			Some((task, _)) => div()
				.min_w_0()
				.text_color(theme.text_3)
				.child(sheen(div().truncate().child(words::looking_at(task, cx))))
				.into_any_element(),
			None => self.when(agent, cx),
		};
		let count = match &agent.doing {
			Some((_, since)) => Some(common::ago(*since, now, cx)),
			None => agent.uses.map(|uses| words::times(uses as usize, cx)),
		};
		let foot = div()
			.mt(px(12.))
			.pt(px(11.))
			.h(px(28.))
			.flex()
			.items_center()
			.gap(px(8.))
			.border_t_1()
			.border_color(theme.line_1)
			.text_px(12.)
			.text_color(theme.text_3);
		let foot = match &agent.source {
			Source::Included => foot
				.child(icon(IconName::Box).size(13.))
				.child(words::comes_with(cx)),
			Source::Made => foot
				.children(helper.map(|bot| look::bot(bot, 14., true)))
				.children(helper.map(|bot| words::made_by(&bot.name, cx))),
			Source::Found {
				tool,
				shown,
				machine,
				..
			} => foot
				.child(agent_mark(look::mark(*tool), 13., false, cx))
				.child(
					div()
						.min_w_0()
						.truncate()
						.mono()
						.text_px(11.5)
						.child(shown.clone()),
				)
				.child(
					div()
						.ml_auto()
						.flex_none()
						.child(machine_name(*machine, cx)),
				),
		};
		card(cx)
			.rounded(px(14.))
			.h(px(188.))
			.px(px(18.))
			.pt(px(18.))
			.pb(px(14.))
			.flex()
			.flex_col()
			.child(
				div()
					.flex()
					.items_start()
					.child(look::face(("agent", id), agent.face, 52.))
					.child(
						div().ml_auto().mt(px(-6.)).mr(px(-6.)).child(
							hint(("swap-hint", id), words::swap(cx))
								.side(HintSide::Above)
								.align(HintAlign::Right)
								.child(menu),
						),
					),
			)
			.child(
				div()
					.mt_auto()
					.flex()
					.items_baseline()
					.gap(px(8.))
					.child(
						div()
							.max_w(px(180.))
							.truncate()
							.type_size(15., 20.)
							.weight(600.)
							.child(words::name_of(agent, cx)),
					)
					.child(
						div()
							.min_w_0()
							.truncate()
							// Up to the baseline of the name.
							.relative()
							.top(px(-1.5))
							.text_color(theme.text_3)
							.child(words::summary(&agent.title, cx)),
					),
			)
			.child(
				div()
					.mt(px(5.))
					.h(px(20.))
					.flex()
					.items_center()
					.gap(px(8.))
					.type_size(14., 20.)
					.child(second)
					.children(count.map(|count| {
						div()
							.ml_auto()
							.flex_none()
							.text_px(12.)
							.text_color(theme.text_3)
							.tabular()
							.child(count)
					})),
			)
			.child(foot)
			.into_any_element()
	}

	/// When it comes, in words that open what there is to choose.
	fn when(&self, agent: &Specialist, cx: &Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let (id, now) = (agent.id, agent.when());
		let number = id.0 as u64;
		let words = div()
			.id(("when", number))
			.min_w_0()
			.truncate()
			.text_color(theme.text_2)
			.hover(|style| style.text_color(theme.text_1))
			.child(words::comes(agent, cx));
		let choice = |when: When| {
			let state = self.state.clone();
			let choose = move |_: &mut Window, cx: &mut App| {
				let request = AgentRequest::When(id, when);
				state.read(cx).send(Command::Agents(request));
			};
			menu_item(words::comes_when(when, cx), choose).chosen(when == now)
		};
		menu(("when-menu", number), words::when_it_comes(cx), words)
			.by_keyboard()
			.items(When::ALL.into_iter().map(choice))
			.into_any_element()
	}

	fn find_card(&self, cx: &Context<Self>) -> AnyElement {
		use astreo_engine::{BotShape, Face};
		let theme = cx.theme();
		let go = self.go(Screen::Market(MarketPage::Front));
		let faces = [
			(BotShape::Ball, 0xee5f9f),
			(BotShape::Peak, 0x45b07f),
			(BotShape::Drop, 0xbb5fd6),
			(BotShape::Hexagon, 0xe8824a),
		];
		div()
			.id("find-another")
			.role(Role::Button)
			.tab_index(0)
			.h(px(188.))
			.p(px(18.))
			.flex()
			.flex_col()
			.rounded(px(14.))
			.border_1()
			.border_color(theme.line_2)
			.hover(|style| style.bg(theme.fill_1))
			.on_click(move |_, _, cx| go(cx))
			// The border is inside the box, so the padding gives its pixel back.
			.p(px(17.))
			.child(
				div().h(px(52.)).flex().items_center().gap(px(5.)).children(
					faces.into_iter().enumerate().map(|(n, (shape, color))| {
						look::face(("find", n), Face { shape, color }, 34.)
					}),
				),
			)
			.child(
				div()
					.mt_auto()
					.flex()
					.items_center()
					.gap(px(8.))
					.type_size(15., 20.)
					.weight(600.)
					.child(icon(IconName::Search).size(15.))
					.child(words::find_another(cx)),
			)
			.child(
				div()
					.mt(px(5.))
					.truncate()
					.type_size(14., 20.)
					.text_color(theme.text_3)
					.child(words::where_to_find(cx)),
			)
			.into_any_element()
	}

	fn findings(&self, findings: &[Finding], narrow: bool, cx: &Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let now = self.state.read(cx).now;
		let rows = findings.iter().enumerate().map(|(n, finding)| {
			let status = match finding.status {
				FindingStatus::Fixed => div()
					.flex()
					.items_center()
					.gap(px(6.))
					.text_color(theme.text_2)
					.child(icon(IconName::Check).size(13.).color(theme.ok))
					.child(words::fixed(cx)),
				FindingStatus::Asks => div().text_color(theme.warn).child(words::asks_you(cx)),
			};
			let task = div()
				.w(px(220.))
				.flex_none()
				.flex()
				.items_center()
				.gap(px(8.))
				.text_color(theme.text_2)
				.child(tile(look::tile(finding.project), 18.))
				.child(div().min_w_0().truncate().child(finding.task.clone()));
			div()
				.flex()
				.items_center()
				.gap(px(12.))
				.h(px(if n == 0 { 46. } else { 47. }))
				.when(n > 0, |row| row.border_t_1().border_color(theme.line_1))
				.pl(px(14.))
				.pr(px(16.))
				.child(look::face(("finding", n), finding.face, 24.))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.truncate()
						.type_size(14., 20.)
						.child(finding.text.clone()),
				)
				.when(!narrow, |row| row.child(task))
				.child(div().w(px(108.)).flex_none().child(status))
				.child(
					div()
						.w(px(48.))
						.flex_none()
						.flex()
						.justify_end()
						.text_px(12.)
						.text_color(theme.text_3)
						.tabular()
						.child(common::ago(finding.at, now, cx)),
				)
		});
		div()
			.mt(px(32.))
			.child(
				div()
					.mb(px(12.))
					.type_size(14., 20.)
					.weight(600.)
					.child(words::what_they_saw(cx)),
			)
			.child(card(cx).rounded(px(14.)).overflow_hidden().children(rows))
			.into_any_element()
	}

	fn shelf(&self, width: f32, cx: &Context<Self>) -> AnyElement {
		let agents = self.state.read(cx).agents.clone();
		let inside = (width - 64.).min(928.);
		let columns = if inside >= 780. {
			3
		} else if inside >= 500. {
			2
		} else {
			1
		};
		let mut cells: Vec<AnyElement> = agents
			.mine
			.iter()
			.map(|agent| self.card(agent, cx))
			.collect();
		cells.push(self.find_card(cx));
		let mut cells = cells.into_iter().peekable();
		let mut rows = Vec::new();
		while cells.peek().is_some() {
			let row: Vec<AnyElement> = cells.by_ref().take(columns).collect();
			let missing = columns - row.len();
			rows.push(
				div()
					.flex()
					.gap(px(14.))
					.children(
						row.into_iter()
							.map(|cell| div().flex_1().min_w_0().child(cell)),
					)
					.children((0..missing).map(|_| div().flex_1().min_w_0())),
			);
		}
		div()
			.id("shelf")
			.flex_1()
			.min_h_0()
			.overflow_y_scroll()
			.p(px(32.))
			.child(
				div()
					.w_full()
					.max_w(px(928.))
					.mx_auto()
					.child(div().flex().flex_col().gap(px(14.)).children(rows))
					.when(!agents.findings.is_empty(), |column| {
						column.child(self.findings(&agents.findings, inside < 700., cx))
					}),
			)
			.into_any_element()
	}

	/// One of the three faces of the empty screen.
	fn starter(
		&self,
		n: usize,
		listing: Option<&Listing>,
		name: String,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let theme = cx.theme();
		let (chosen, on) = (self.chosen, self.chosen == n);
		// Where each face looks while another one is in front.
		let gaze = match (chosen, n) {
			_ if on => (0., 0.),
			(0, 1) => (-4.3, -0.6),
			(1, 0) | (2, 0 | 1) => (1.6, -0.6),
			_ => (0., 0.),
		};
		let dashed = theme.text_3;
		let key = listing.map(|listing| listing.key.clone());
		let shape = listing.map(|listing| listing.face);
		let state = self.state.clone();
		let market = self.go(Screen::Market(MarketPage::Front));
		let picture = move |grown: f32| {
			let size = 84. + 5.88 * grown;
			let place = div()
				.absolute()
				.left(px((84. - size) / 2.))
				.top(px(-10. * grown - (size - 84.) / 2.))
				.opacity(0.6 + 0.4 * grown);
			match shape {
				Some(face) => {
					place.child(look::face(("starter", n), face, size).looking(gaze.0, gaze.1))
				}
				None => {
					let scale = size / 84.;
					place.child(
						div()
							.m(px(5. * scale))
							.size(px(74. * scale))
							.flex()
							.items_center()
							.justify_center()
							.rounded_full()
							.border(px(1.5))
							.border_dashed()
							.border_color(dashed)
							.child(icon(IconName::Plus).size(23. * scale).stroke(1.1)),
					)
				}
			}
		};
		let still = cx.reduce_motion();
		let picture = if on && !still {
			div().relative().size(px(84.)).child(div().with_animation(
				("rise", n),
				Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
				move |place, t| place.child(picture(t)),
			))
		} else {
			div()
				.relative()
				.size(px(84.))
				.child(picture(if on { 1. } else { 0. }))
		};
		div()
			.id(("starter", n))
			.role(Role::Button)
			.aria_label(name.clone())
			.tab_index(0)
			.w(px(110.))
			.pt(px(14.))
			.pb(px(10.))
			.flex()
			.flex_col()
			.items_center()
			.rounded(px(16.))
			.on_hover(cx.listener(move |screen, over: &bool, _, cx| {
				if *over && screen.chosen != n {
					screen.chosen = n;
					cx.notify();
				}
			}))
			.on_click(move |_, _, cx| match &key {
				Some(key) => state
					.read(cx)
					.send(Command::Agents(AgentRequest::Add(key.clone()))),
				None => market(cx),
			})
			.child(picture)
			.child(
				div()
					.mt(px(14.))
					.type_size(14., 20.)
					.weight(500.)
					.text_color(if on { theme.text_1 } else { theme.text_2 })
					.child(name),
			)
			.into_any_element()
	}

	fn empty(&self, cx: &mut Context<Self>) -> AnyElement {
		let agents = self.state.read(cx).agents.clone();
		let theme = cx.theme();
		let (card_color, line, pane_color) = (theme.card, theme.line_2, theme.pane);
		let circles = agents.installed.iter().enumerate().map(|(n, installed)| {
			// A ring of the pane around each, which parts it from the one it covers.
			div()
				.size(px(66.))
				.when(n > 0, |circle| circle.ml(px(-20.)))
				.flex()
				.items_center()
				.justify_center()
				.rounded_full()
				.bg(pane_color)
				.child(
					div()
						.size(px(58.))
						.flex()
						.items_center()
						.justify_center()
						.rounded_full()
						.bg(card_color)
						.border_1()
						.border_color(line)
						.child(agent_mark(look::mark(installed.tool), 24., false, cx)),
				)
		});
		let circles: Vec<_> = circles.collect();
		let listed = |key: &str| {
			agents
				.market
				.iter()
				.find(|listing| listing.key == key)
				.cloned()
		};
		let (reviewer, security) = (listed("reviewer"), listed("security"));
		let name = |listing: &Option<std::sync::Arc<Listing>>, cx: &App| {
			listing
				.as_ref()
				.map(|listing| words::name(&listing.title, cx))
				.unwrap_or_default()
		};
		let caption = match self.chosen {
			0 => reviewer.as_ref().map(|l| words::pitch(&l.title, cx)),
			1 => security.as_ref().map(|l| words::pitch(&l.title, cx)),
			_ => Some(words::from_the_market(cx).into()),
		};
		let names = (name(&reviewer, cx), name(&security, cx));
		let faces = [
			self.starter(0, reviewer.as_deref(), names.0, cx),
			self.starter(1, security.as_deref(), names.1, cx),
			self.starter(2, None, words::another(cx).into(), cx),
		];
		let theme = cx.theme();
		let has_tools = !agents.installed.is_empty();
		let choose = self.go(Screen::Market(MarketPage::Yours));
		div()
			.id("empty")
			.flex_1()
			.min_h_0()
			.overflow_y_scroll()
			.flex()
			.flex_col()
			.items_center()
			.px(px(32.))
			.pb(px(40.))
			.child(
				div()
					.my_auto()
					.w_full()
					.max_w(px(640.))
					.flex_none()
					.flex()
					.flex_col()
					.items_center()
					.text_center()
					.when(has_tools, |column| {
						column
							.child(div().flex().mt(px(-5.)).mb(px(17.)).children(circles))
							.child(
								div()
									.type_size(26., 34.)
									.weight(600.)
									.letter_spacing(-0.02)
									.child(words::bring_yours(cx)),
							)
							.child(
								div().mt(px(22.)).child(
									button("choose", words::choose_which(cx))
										.kind(ButtonKind::Main)
										.height(36.)
										.roomy()
										.on_click(move |_, _, cx| choose(cx)),
								),
							)
					})
					.child(
						div()
							.when(has_tools, |title| title.mt(px(64.)))
							.type_size(17., 24.)
							.weight(600.)
							.letter_spacing(-0.01)
							.child(words::or_start(cx)),
					)
					.child(div().mt(px(14.)).flex().children(faces))
					.child(
						div()
							.mt(px(18.))
							.h(px(50.))
							.type_size(17., 25.)
							.weight(500.)
							.letter_spacing(-0.012)
							.text_color(theme.text_1)
							.children(caption),
					),
			)
			.into_any_element()
	}
}

pub(super) fn machine_name(machine: Machine, cx: &App) -> impl IntoElement {
	let theme = cx.theme();
	let (picture, name) = match machine {
		Machine::Mac => (IconName::Laptop, "Mac"),
		Machine::Pc => (IconName::Tower, "PC"),
	};
	div()
		.flex()
		.items_center()
		.gap(px(5.))
		.whitespace_nowrap()
		.text_px(12.)
		.text_color(theme.text_2)
		.child(icon(picture).size(13.).color(theme.text_3))
		.child(name)
}

impl Render for AgentsScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let state = self.state.read(cx);
		let agents = state.agents.clone();
		let around = if state.sidebar_open { AROUND } else { 8. };
		let width = f32::from(window.viewport_size().width) - around;
		let empty = agents.ready && agents.mine.is_empty();
		let body = if !agents.ready {
			None
		} else if empty {
			Some(self.empty(cx))
		} else {
			Some(self.shelf(width, cx))
		};
		let theme = cx.theme();
		div()
			.size_full()
			.flex()
			.flex_col()
			.child(
				top_bar(&self.state)
					.child(
						div()
							.ml(px(6.))
							.flex_none()
							.weight(600.)
							.child(text::agents::agents(cx)),
					)
					.when(agents.ready && !empty, |bar| {
						bar.child(
							div()
								.min_w_0()
								.truncate()
								.text_color(theme.text_3)
								.child(words::one_thing(cx)),
						)
					}),
			)
			.child(panes().child(pane(false, cx).flex_1().children(body)))
	}
}
