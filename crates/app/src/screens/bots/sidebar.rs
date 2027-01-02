//! The column of the bots, in place of the one of the projects.

use std::sync::Arc;

use astreo_engine::{Bot, BotState, Command, TaskState};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, dot, field_area, icon,
	icon_button, row_label, sheen,
};
use gpui::{
	App, Context, Div, Entity, Focusable, Render, Role, SharedString, Stateful, Subscription,
	Window, div, prelude::*, px,
};

use super::{acts, inner_line, make_new_bot};
use crate::{
	AppState, Changed, MarketPage, Screen,
	actions::ToggleSidebar,
	chrome::{title_bar, window_buttons},
	keys, look,
	sidebar::Sidebar,
	state::Side,
	text::{bots as text, plain, sidebar as shared},
};

pub struct BotsSidebar {
	state: Entity<AppState>,
	/// Where the person writes the name of the bot they look for.
	search: Option<Entity<Field>>,
	_subscriptions: [Subscription; 1],
}

impl BotsSidebar {
	pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, |_, _, event, cx| match event {
			Changed::World | Changed::Screen | Changed::Time | Changed::Failure => cx.notify(),
			Changed::There | Changed::Agents => cx.notify(),
			_ => {}
		});
		Self {
			state,
			search: None,
			_subscriptions: [subscription],
		}
	}

	fn open(&mut self, screen: Screen, cx: &mut Context<Self>) {
		self.state.update(cx, |state, cx| state.open(screen, cx));
	}

	fn start_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.placeholder(text::search(cx))
				.label(text::search(cx))
				.type_size(13., 18.)
				.rows(1, 1)
				.enter_sends()
		});
		cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
			FieldEvent::Sent => this.open_found(window, cx),
			FieldEvent::Changed => cx.notify(),
			_ => {}
		})
		.detach();
		field.focus_handle(cx).focus(window, cx);
		self.search = Some(field);
		cx.notify();
	}

	fn stop_search(&mut self, cx: &mut Context<Self>) {
		self.search = None;
		cx.notify();
	}

	/// The bots that show: all, or the ones with what was written in their name or purpose.
	fn shown(&self, cx: &App) -> Vec<Arc<Bot>> {
		let words = self
			.search
			.as_ref()
			.map(|field| plain(field.read(cx).text().trim()))
			.unwrap_or_default();
		let bots = self.state.read(cx).world.bots.iter();
		bots.filter(|bot| plain(&bot.name).contains(&words) || plain(&bot.purpose).contains(&words))
			.cloned()
			.collect()
	}

	fn open_found(&mut self, _: &mut Window, cx: &mut Context<Self>) {
		if let Some(bot) = self.shown(cx).first() {
			let found = Screen::Bot(bot.id);
			self.stop_search(cx);
			self.open(found, cx);
		}
	}

	fn head(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		title_bar("bots-bar", window, cx)
			.pl(px(6.))
			.child(window_buttons(cx))
			.child(
				div().ml_auto().child(
					icon_button("hide-sidebar", IconName::Sidebar, shared::hide(cx))
						.key(keys::name(&ToggleSidebar, cx))
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.state.update(cx, |state, cx| state.toggle_sidebar(cx));
						})),
				),
			)
	}

	fn back(&self, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let waiting = self
			.state
			.read(cx)
			.world
			.tasks()
			.filter(|task| matches!(task.state, TaskState::Waiting(_)))
			.count();
		let name: SharedString = match waiting {
			0 => text::back(cx).into(),
			count => text::back_waiting(count, cx).into(),
		};
		div()
			.id("to-projects")
			.role(Role::Button)
			.aria_label(name)
			.tab_index(0)
			.flex_none()
			.flex()
			.items_center()
			.gap(px(9.))
			.h(px(30.))
			.pl(px(8.))
			.pr(px(9.))
			.rounded(px(7.))
			.text_color(theme.text_2)
			.hover(|style| style.bg(theme.fill_1).text_color(theme.text_1))
			.focus_visible(|style| style.shadow(inner_line(theme.accent, 2.)))
			.child(icon(IconName::ChevronLeft))
			.child(text::back(cx))
			.when(waiting > 0, |row| {
				row.child(
					div()
						.ml_auto()
						.tabular()
						.small()
						.text_color(theme.warn_ink)
						.child(waiting.to_string()),
				)
			})
			.on_click(cx.listener(|this, _, _, cx| {
				this.state.update(cx, |state, cx| {
					state.show_side(Side::Projects, cx);
					if matches!(
						state.screen,
						Screen::Today | Screen::Agents | Screen::Market(_)
					) {
						state.open(Screen::Home, cx);
					}
				});
			}))
	}

	fn start_row(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let row = div().flex_none().flex().gap(px(6.));
		if let Some(field) = &self.search {
			return row.child(
				div()
					.id("bot-search")
					.flex_1()
					.flex()
					.items_center()
					.gap(px(9.))
					.h(px(30.))
					.pl(px(9.))
					.pr(px(2.))
					.rounded(px(8.))
					.bg(theme.fill_2)
					.on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
						if event.keystroke.key == "escape" {
							this.stop_search(cx);
						}
					}))
					.child(icon(IconName::Search).color(theme.text_3))
					.child(
						div()
							.flex_1()
							.min_w_0()
							.child(field_area(field, cx).child(field.clone())),
					)
					.child(
						icon_button("stop-search", IconName::Close, text::stop_searching(cx))
							.size(26., 12.)
							.hint(HintSide::Below, HintAlign::Right)
							.on_click(cx.listener(|this, _, _, cx| this.stop_search(cx))),
					),
			);
		}
		row.child(
			div()
				.id("new-bot")
				.role(Role::Button)
				.aria_label(text::new_bot(cx))
				.tab_index(0)
				.flex_1()
				.flex()
				.items_center()
				.gap(px(11.))
				.h(px(30.))
				.pl(px(9.))
				.pr(px(8.))
				.rounded(px(8.))
				.bg(theme.fill_2)
				.weight(500.)
				.hover(|style| style.bg(theme.fill_3))
				.focus_visible(|style| style.shadow(inner_line(theme.accent, 2.)))
				.child(icon(IconName::Plus))
				.child(text::new_bot(cx))
				.on_click(cx.listener(|this, _, _, cx| make_new_bot(&this.state, cx))),
		)
		.child(
			icon_button("search-bot", IconName::Search, text::search(cx))
				.size(30., 14.)
				.radius(8.)
				.background(theme.fill_2)
				.hint(HintSide::Below, HintAlign::Right)
				.on_click(cx.listener(|this, _, window, cx| this.start_search(window, cx))),
		)
	}

	fn sections(&self, cx: &mut Context<Self>) -> impl IntoElement {
		let now = self.state.read(cx).screen;
		let here = move |page: Screen| match page {
			Screen::Market(_) => matches!(now, Screen::Market(_)),
			page => now == page,
		};
		let market = Screen::Market(MarketPage::default());
		let pages = [
			(Screen::Today, IconName::Today, text::today(cx)),
			(Screen::Agents, IconName::Bot, text::agents(cx)),
			(market, IconName::Market, text::market(cx)),
		];
		let theme = cx.theme();
		let rows = pages.map(|(page, drawing, name)| {
			let open = here(page);
			div()
				.id(name)
				.role(Role::Button)
				.aria_label(name)
				.aria_selected(open)
				.tab_index(0)
				.flex()
				.items_center()
				.gap(px(11.))
				.h(px(30.))
				.pl(px(9.))
				.pr(px(8.))
				.rounded(px(7.))
				.weight(500.)
				.focus_visible(|style| style.shadow(inner_line(theme.accent, 2.)))
				.map(|row| match open {
					true => row.bg(theme.fill_3),
					false => row
						.text_color(theme.text_2)
						.hover(|style| style.bg(theme.fill_2)),
				})
				.child(icon(drawing).size(15.).color(if open {
					theme.text_1
				} else {
					theme.text_3
				}))
				.child(name)
				.on_click(cx.listener(move |this, _, _, cx| this.open(page, cx)))
		});
		div()
			.flex_none()
			.flex()
			.flex_col()
			.gap(px(1.))
			.mt(px(10.))
			.mb(px(14.))
			.children(rows)
	}

	fn section(
		&self,
		name: &'static str,
		bots: &[Arc<Bot>],
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Option<Div> {
		let rows: Vec<_> = bots.iter().map(|bot| self.row(bot, window, cx)).collect();
		(!rows.is_empty()).then(|| {
			div()
				.flex_none()
				.flex()
				.flex_col()
				.gap(px(1.))
				.child(row_label(name, cx))
				.children(rows)
		})
	}

	fn row(&self, bot: &Arc<Bot>, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
		let (id, pinned) = (bot.id, bot.pinned);
		let (inside, shows) = acts(("bot-acts", id.0 as u64), window, cx);
		let state = self.state.read(cx);
		let open = state.screen == Screen::Bot(id);
		let time = text::said_at(bot.changed_at, state.now, cx);
		let theme = cx.theme();
		let news = bot.state == BotState::News && !open;
		let said = div()
			.min_w_0()
			.truncate()
			.text_color(match bot.state {
				BotState::Waiting => theme.warn_ink,
				BotState::News => theme.text_2,
				_ => theme.text_3,
			})
			.child(bot.last.clone());
		let (pin, pin_name) = match pinned {
			true => (IconName::Pinned, text::unpin(cx)),
			false => (IconName::Pin, text::pin(cx)),
		};
		div()
			.id(("bot-row", id.0 as u64))
			.group("bot")
			.relative()
			.child(
				div()
					.id(("bot", id.0 as u64))
					.role(Role::Button)
					.aria_label(bot.name.clone())
					.aria_selected(open)
					.tab_index(0)
					.flex()
					.items_center()
					.gap(px(10.))
					.h(px(46.))
					.pl(px(7.))
					.pr(px(8.))
					.rounded(px(8.))
					.when(open, |row| row.bg(theme.fill_3))
					.focus_visible(|style| style.shadow(inner_line(theme.accent, 2.)))
					.when(!open, |row| row.hover(|style| style.bg(theme.fill_2)))
					.child(look::bot(bot, 30., open))
					.child(
						div()
							.flex_1()
							.min_w_0()
							.child(
								div()
									.flex()
									.gap(px(8.))
									.child(
										div()
											.flex_1()
											.min_w_0()
											.truncate()
											.weight(if news { 600. } else { 500. })
											.when(bot.state == BotState::Paused, |name| {
												name.text_color(theme.text_3)
											})
											.child(bot.name.clone()),
									)
									.child(
										div()
											.flex_none()
											.tabular()
											.small()
											.text_color(theme.text_3)
											.when(shows, |time| time.opacity(0.))
											.group_hover("bot", |style| style.opacity(0.))
											.child(time),
									),
							)
							.child(
								div()
									.flex()
									.justify_between()
									.mt(px(2.))
									.type_size(12., 16.)
									.child(if bot.state == BotState::Working {
										sheen(said).into_any_element()
									} else {
										said.into_any_element()
									})
									.when(news, |line| {
										let unread = dot(theme.accent, 7.)
											.id("unread")
											.role(Role::Image)
											.aria_label(text::unread(cx));
										line.child(unread.self_center().ml(px(8.)))
									}),
							),
					)
					.on_click(cx.listener(move |this, _, _, cx| this.open(Screen::Bot(id), cx))),
			)
			.child(
				div()
					.absolute()
					.right(px(5.))
					.top(px(5.))
					.id("acts")
					.track_focus(&inside)
					.when(!shows, |acts| acts.opacity(0.))
					.group_hover("bot", |style| style.opacity(1.))
					.child(
						icon_button(("pin", id.0 as u64), pin, pin_name)
							.size(22., 13.)
							.radius(6.)
							.background(theme.fill_3)
							.color(theme.text_1)
							.hint(HintSide::Below, HintAlign::Right)
							.on_click(cx.listener(move |this, _, _, cx| {
								cx.stop_propagation();
								this.state.read(cx).send(Command::PinBot {
									bot: id,
									pinned: !pinned,
								});
							})),
					),
			)
	}
}

impl Render for BotsSidebar {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let shown = self.shown(cx);
		let none = (shown.is_empty() && self.search.is_some()).then(|| {
			div()
				.pl(px(8.))
				.text_color(cx.theme().text_3)
				.child(text::none_found(cx))
		});
		let (pinned, others): (Vec<_>, Vec<_>) = shown.into_iter().partition(|bot| bot.pinned);
		div()
			.size_full()
			.flex()
			.flex_col()
			.pl(px(8.))
			.pr(px(4.))
			.pb(px(6.))
			.child(self.head(window, cx))
			.child(self.back(cx))
			.child(
				div()
					.flex_none()
					.flex()
					.items_center()
					.h(px(32.))
					.my(px(6.))
					.pl(px(8.))
					.type_size(18., 24.)
					.weight(600.)
					.child(text::bots(cx)),
			)
			.child(self.start_row(cx))
			.child(self.sections(cx))
			.child(
				div()
					.id("bots")
					.flex_1()
					.min_h_0()
					.overflow_y_scroll()
					.flex()
					.flex_col()
					.gap(px(12.))
					.children(self.section(text::pinned(cx), &pinned, window, cx))
					.children(self.section(text::others(cx), &others, window, cx))
					.children(none),
			)
			.children(Sidebar::agent_notice(&self.state, cx))
			.children(Sidebar::failed_notice(&self.state, cx))
			.children(Sidebar::silent_notice(&self.state, cx))
			.child(Sidebar::settings_row(&self.state, cx))
	}
}
