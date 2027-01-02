//! Agents to add: made for Astreo, or already in the person's computers.

use astreo_engine::{Agent, AgentRequest, Command, Machine, Section, TaskId};
use astreo_ui::{ActiveTheme, IconName, SearchField, Searched, TextExt, icon, icon_button, pane};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, Render, Role, Stateful,
	Subscription, Window, div, prelude::*, px,
};

use crate::{
	AppState,
	chrome::{panes, top_bar},
	state::{Changed, MarketPage, Screen},
	text::{agents as words, plain},
};

mod detail;
mod front;
mod spotlight;
mod trial;
mod yours;

/// The sidebar and the edges of the window, which the main area does not have.
const AROUND: f32 = 264.;
/// What shows more when the pointer is over it.
const HEADER: &str = "listing-header";
const BANNER: &str = "listing-banner";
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
	/// The task where the person is asked whether to try the one that is open.
	trying: Option<TaskId>,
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
			screen.query = plain(text);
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
			trying: None,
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
		self.trying = None;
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
				Some(self.detail(listing, width, window, cx)),
			),
			(MarketPage::Front, None) => (None, Some(self.front(width, window, cx))),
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

/// Whether every word of the query is somewhere in the texts.
fn matches(query: &str, texts: &[&str]) -> bool {
	let all = plain(&texts.join(" "));
	query.split_whitespace().all(|word| all.contains(word))
}
