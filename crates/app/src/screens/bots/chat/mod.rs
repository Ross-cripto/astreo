//! The conversation with a bot and, beside it once it is asked for, a panel with its tasks, its
//! browser, its terminal and what it can do.

mod agent;
mod asks;
mod browser;
mod face;
mod jobs;
mod panel;
mod pieces;
mod profile;
mod project;
mod talk;
mod upload;
mod week;

use astreo_engine::{BotId, Command, bots::BotCommand};
use astreo_ui::{
	ActiveTheme, ButtonKind, HintAlign, HintSide, IconName, TextExt, button, icon_button, menu,
	menu_item,
};
use gpui::{
	App, BoxShadow, Context, Entity, FocusHandle, Focusable, Hsla, Render, StyleRefinement,
	Subscription, Window, div, prelude::*, px,
};

use crate::{
	AppState, Changed, Screen,
	actions::{StopAgent, TASK, TogglePanel},
	chrome::{panes, top_bar},
	look,
	text::bots as text,
};

use super::inner_line;
use browser::Page;
pub use panel::{Panel, Tab};
pub use talk::TalkView;
use {panel::PanelEvent, talk::TalkEvent};

pub struct BotScreen {
	bot: BotId,
	state: Entity<AppState>,
	talk: Entity<TalkView>,
	panel: Entity<Panel>,
	page: Entity<Page>,
	panel_open: bool,
	/// The person asked to remove the bot, and has to say so once more.
	removing: bool,
	/// Without its bar, as in the drawing of a part of it.
	bare: bool,
	_subscriptions: [Subscription; 3],
}

impl Focusable for BotScreen {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		self.talk.focus_handle(cx)
	}
}

impl BotScreen {
	pub fn new(
		bot: BotId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		// It is in the conversation or in the panel, and never in both.
		let page = cx.new(|cx| Page::new(bot, state.clone(), window, cx));
		let talk = cx.new(|cx| TalkView::new(bot, state.clone(), page.clone(), window, cx));
		let panel = cx.new(|cx| Panel::new(bot, state.clone(), page.clone(), window, cx));
		let subscriptions = [
			cx.subscribe(&state, move |_, _, event, cx| match event {
				Changed::World | Changed::Layout | Changed::Settings => cx.notify(),
				Changed::Bot(id) if *id == bot => cx.notify(),
				_ => {}
			}),
			cx.subscribe(&talk, |this, _, event, cx| match event {
				TalkEvent::OpenBeside => this.show(Tab::Browser, cx),
				TalkEvent::BringBack => this.set_panel_open(false, cx),
			}),
			cx.subscribe(&panel, |this, _, event, cx| match event {
				PanelEvent::Moved => this.place(cx),
			}),
		];
		Self {
			bot,
			state,
			talk,
			panel,
			page,
			panel_open: false,
			removing: false,
			bare: false,
			_subscriptions: subscriptions,
		}
	}

	#[cfg(feature = "sample")]
	pub fn talk(&self) -> &Entity<TalkView> {
		&self.talk
	}

	#[cfg(feature = "sample")]
	pub fn draw_bare(&mut self) {
		self.bare = true;
	}

	#[cfg(feature = "sample")]
	pub fn panel(&self) -> &Entity<Panel> {
		&self.panel
	}

	/// Opens the panel at one of its tabs.
	pub fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
		self.panel.update(cx, |panel, cx| panel.show(tab, cx));
		self.set_panel_open(true, cx);
	}

	pub fn set_panel_open(&mut self, open: bool, cx: &mut Context<Self>) {
		self.panel_open = open;
		self.place(cx);
	}

	/// Tells the conversation what is beside it, which is what it has no room for.
	fn place(&mut self, cx: &mut Context<Self>) {
		let panel = self.panel.read(cx);
		let beside = self
			.panel_open
			.then(|| (panel.tab(cx) == Tab::Browser, panel.width(cx)));
		let page_beside = matches!(beside, Some((true, _)));
		self.page
			.update(cx, |page, cx| page.set_beside(page_beside, cx));
		self.talk.update(cx, |talk, cx| talk.set_beside(beside, cx));
		cx.notify();
	}

	fn remove(&mut self, cx: &mut Context<Self>) {
		let bot = self.bot;
		self.state.update(cx, |state, cx| {
			state.send_bots(BotCommand::Remove(bot));
			state.open(Screen::Today, cx);
		});
	}

	fn bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let bot = state.world.bot(self.bot)?.clone();
		let helper = state.inside(self.bot).helper;
		let bar = top_bar(&self.state)
			.child(look::bot(&bot, 22., true))
			.child(
				div()
					.flex_none()
					.max_w(px(300.))
					.truncate()
					.weight(600.)
					.child(bot.name.clone()),
			)
			.child(
				div()
					.min_w_0()
					.truncate()
					.text_color(theme.text_3)
					.child(bot.purpose.clone()),
			);
		if self.removing {
			return Some(
				bar.action(
					button("remove-sure", text::remove_sure(cx))
						.kind(ButtonKind::Danger)
						.on_click(cx.listener(|this, _, _, cx| this.remove(cx))),
				)
				.action(
					icon_button("keep-it", IconName::Close, text::keep_it(cx))
						.size(28., 13.)
						.hint(HintSide::Below, HintAlign::Right)
						.on_click(cx.listener(|this, _, _, cx| {
							this.removing = false;
							cx.notify();
						})),
				),
			);
		}
		let (id, pinned) = (bot.id, bot.pinned);
		let (pin, pin_name, pin_color) = if pinned {
			(IconName::Pinned, text::unpin(cx), theme.text_1)
		} else {
			(IconName::Pin, text::pin(cx), theme.text_3)
		};
		let (glyph, panel_name) = if self.panel_open {
			(IconName::PanelOpen, text::hide_panel(cx))
		} else {
			(IconName::Panel, text::show_panel(cx))
		};
		let (change, remove) = (cx.entity().downgrade(), cx.entity().downgrade());
		let more = menu(
			"more-menu",
			text::more(cx),
			icon_button("more", IconName::More, text::more(cx))
				.hint(HintSide::Below, HintAlign::Right),
		)
		.place(HintSide::Below, HintAlign::Right)
		.item(menu_item(text::change_face(cx), move |window, cx| {
			change
				.update(cx, |this, cx| {
					this.show(Tab::Profile, cx);
					this.panel
						.update(cx, |panel, cx| panel.change_bot(window, cx));
				})
				.ok();
		}));
		let (state, paused) = (self.state.clone(), self.state.read(cx).inside(id).paused);
		let rests = match paused {
			true => text::wake_bot(cx),
			false => text::pause_bot(cx),
		};
		let more = more.item(menu_item(rests, move |_, cx| {
			state.read(cx).send_bots(BotCommand::Pause {
				bot: id,
				paused: !paused,
			});
		}));
		let more = if helper {
			more
		} else {
			more.item(
				menu_item(text::remove_bot(cx), move |_, cx| {
					remove
						.update(cx, |this, cx| {
							this.removing = true;
							cx.notify();
						})
						.ok();
				})
				.danger(),
			)
		};
		Some(
			bar.action(
				icon_button("pin", pin, pin_name)
					.size(28., 15.)
					.color(pin_color)
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(cx.listener(move |this, _, _, cx| {
						this.state.read(cx).send(Command::PinBot {
							bot: id,
							pinned: !pinned,
						});
					})),
			)
			.action(
				icon_button("toggle-panel", glyph, panel_name)
					.size(28., 15.)
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(cx.listener(|this, _, _, cx| {
						this.set_panel_open(!this.panel_open, cx);
					})),
			)
			.action(more),
		)
	}
}

impl Render for BotScreen {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let fill = StyleRefinement::default().size_full();
		let wanted = self.panel_open.then(|| self.panel.read(cx).width(cx));
		let (_, panel) = widths(window, self.state.read(cx).sidebar_open, wanted);
		if self.bare {
			let talk = div().size_full().p(px(6.)).child(self.talk.clone());
			return talk.into_any_element();
		}
		div()
			.size_full()
			.flex()
			.flex_col()
			.key_context(TASK)
			.on_action(cx.listener(|this, _: &StopAgent, _, cx| {
				if std::mem::take(&mut this.removing) {
					cx.notify();
				} else {
					this.state.read(cx).send_bots(BotCommand::Stop(this.bot));
				}
			}))
			.on_action(cx.listener(|this, _: &TogglePanel, _, cx| {
				this.set_panel_open(!this.panel_open, cx);
			}))
			.children(self.bar(cx))
			.child(
				panes()
					.child(
						div()
							.flex_1()
							.min_w_0()
							.h_full()
							.child(self.talk.clone().cached(fill.clone())),
					)
					.when(self.panel_open, |row| {
						row.child(
							div()
								.flex_none()
								.w(px(panel))
								.h_full()
								.child(self.panel.clone().cached(fill)),
						)
					}),
			)
			.into_any_element()
	}
}

/// How wide the conversation and the panel beside it are, when the panel would like `wanted`.
fn widths(window: &Window, sidebar_open: bool, wanted: Option<f32>) -> (f32, f32) {
	const SIDEBAR: f32 = 256.;
	const MARGINS: f32 = 8.;
	const GAP: f32 = 6.;
	const LEAST: f32 = 320.;
	let sidebar = if sidebar_open { SIDEBAR } else { 0. };
	let room = f32::from(window.viewport_size().width) - sidebar - MARGINS;
	match wanted {
		Some(wanted) => {
			let room = room - GAP;
			let panel = wanted.min(room - LEAST).max(0.);
			(room - panel, panel)
		}
		None => (room, 0.),
	}
}

/// A ring around a box.
fn ring(color: Hsla, width: f32) -> BoxShadow {
	BoxShadow::new(px(0.), px(0.), color).spread_radius(px(width))
}
