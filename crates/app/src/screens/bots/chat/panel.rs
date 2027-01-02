//! What is beside the conversation with a bot. Each bot has only the tabs it uses.

use astreo_engine::BotId;
use astreo_ui::{ActiveTheme, HintAlign, HintSide, IconName, TextExt, icon, icon_button, pane};
use gpui::{
	App, Context, Div, Entity, EventEmitter, Render, Role, Stateful, Subscription, Window, div,
	prelude::*, px,
};

use super::{
	browser::{self, Page, control},
	jobs::Jobs,
	profile::Profile,
};
use crate::{AppState, Changed, text::bots as text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
	Jobs,
	Browser,
	Terminal,
	Profile,
}

pub(super) enum PanelEvent {
	/// It shows something else, which may need another width.
	Moved,
}

pub struct Panel {
	bot: BotId,
	state: Entity<AppState>,
	/// The one the person chose. What is shown is this one while the bot uses it.
	tab: Option<Tab>,
	/// What was shown the last time it was told.
	told: Option<(Tab, f32)>,
	page: Entity<Page>,
	jobs: Entity<Jobs>,
	profile: Entity<Profile>,
	_subscriptions: [Subscription; 2],
}

impl EventEmitter<PanelEvent> for Panel {}

impl Panel {
	pub(super) fn new(
		bot: BotId,
		state: Entity<AppState>,
		page: Entity<Page>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let follows = cx.observe(&page, |_, _, cx| cx.notify());
		let subscription = cx.subscribe(&state, move |this: &mut Self, _, event, cx| match event {
			Changed::Bot(id) if *id == bot => {
				this.tell(cx);
				cx.notify();
			}
			Changed::Settings | Changed::Time => cx.notify(),
			_ => {}
		});
		let jobs = cx.new(|cx| Jobs::new(bot, state.clone(), window, cx));
		let profile = cx.new(|cx| Profile::new(bot, state.clone(), window, cx));
		Self {
			bot,
			state,
			tab: None,
			told: None,
			page,
			jobs,
			profile,
			_subscriptions: [subscription, follows],
		}
	}

	fn tabs(&self, cx: &App) -> Vec<Tab> {
		let inside = self.state.read(cx).inside(self.bot);
		let mut tabs = vec![Tab::Jobs];
		if inside.browser.is_some() {
			tabs.push(Tab::Browser);
		}
		if !inside.commands.is_empty() {
			tabs.push(Tab::Terminal);
		}
		tabs.push(Tab::Profile);
		tabs
	}

	pub fn tab(&self, cx: &App) -> Tab {
		if let Some(tab) = self.tab.filter(|tab| self.tabs(cx).contains(tab)) {
			return tab;
		}
		if self.state.read(cx).inside(self.bot).jobs.is_empty() {
			Tab::Profile
		} else {
			Tab::Jobs
		}
	}

	pub(super) fn width(&self, cx: &App) -> f32 {
		match self.tab(cx) {
			Tab::Jobs if self.state.read(cx).inside(self.bot).jobs.is_empty() => 484.,
			Tab::Jobs | Tab::Terminal => 400.,
			Tab::Browser => 660.,
			Tab::Profile if self.tabs(cx).contains(&Tab::Terminal) => 380.,
			Tab::Profile => 340.,
		}
	}

	pub fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
		self.tab = Some(tab);
		self.tell(cx);
		cx.notify();
	}

	fn tell(&mut self, cx: &mut Context<Self>) {
		let now = Some((self.tab(cx), self.width(cx)));
		if self.told != now {
			self.told = now;
			cx.emit(PanelEvent::Moved);
		}
	}

	/// Opens its profile to be changed.
	pub(super) fn change_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.profile
			.update(cx, |profile, cx| profile.start_changing(window, cx));
	}

	#[cfg(feature = "sample")]
	pub fn open_first_job(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let inside = self.state.read(cx).inside(self.bot);
		if let Some(job) = inside.jobs.first() {
			self.jobs
				.update(cx, |jobs, cx| jobs.toggle(job.id, window, cx));
		}
	}

	fn bar(&self, cx: &mut Context<Self>) -> Stateful<Div> {
		let theme = cx.theme();
		let shown = self.tab(cx);
		let inside = self.state.read(cx).inside(self.bot);
		let browser = inside.browser.as_ref().filter(|_| shown == Tab::Browser);
		let tabs = self.tabs(cx).into_iter().enumerate().map(|(index, tab)| {
			let (glyph, name) = match tab {
				Tab::Jobs => (IconName::Tasks, text::jobs(cx)),
				Tab::Browser => (IconName::Globe, text::browser(cx)),
				Tab::Terminal => (IconName::Terminal, text::terminal(cx)),
				Tab::Profile => (IconName::Note, text::profile(cx)),
			};
			let align = if index == 0 {
				HintAlign::Left
			} else {
				HintAlign::Center
			};
			icon_button(("tab", tab as usize), glyph, name)
				.size(26., 15.)
				.width(32.)
				.radius(6.)
				.selected(tab == shown)
				.hint(HintSide::Above, align)
				.on_click(cx.listener(move |this, _, _, cx| this.show(tab, cx)))
		});
		div()
			.id("tabs")
			.role(Role::TabList)
			.aria_label(text::panel_tabs(cx))
			.flex_none()
			.flex()
			.items_center()
			.gap(px(2.))
			.h(px(37.))
			.px(px(6.))
			.border_b_1()
			.border_color(theme.line_1)
			.children(tabs)
			.children(browser.map(|browser| {
				div()
					.ml_auto()
					.child(control(self.bot, browser, &self.state, cx))
			}))
	}

	/// The commands it has run, the last one below as in a terminal.
	fn terminal(&self, cx: &App) -> Stateful<Div> {
		let theme = cx.theme();
		let state = self.state.read(cx);
		let inside = state.inside(self.bot);
		let commands = inside.commands.iter().enumerate().map(|(index, ran)| {
			let (glyph, color) = if ran.good {
				(IconName::Check, theme.ok)
			} else {
				(IconName::Close, theme.bad)
			};
			div()
				.id(index)
				.flex()
				.items_start()
				.gap(px(9.))
				.py(px(5.))
				.child(
					div()
						.flex_none()
						.h(px(18.))
						.flex()
						.items_center()
						.child(icon(glyph).size(13.).color(color)),
				)
				.child(
					div()
						.flex_1()
						.min_w_0()
						.mono()
						.type_size(12.5, 18.)
						.child(ran.line.clone()),
				)
				.child(
					div()
						.flex_none()
						.type_size(12., 18.)
						.tabular()
						.text_color(theme.text_3)
						.child(text::said_at(ran.at, state.now, cx)),
				)
		});
		div()
			.id("terminal")
			.size_full()
			.overflow_y_scroll()
			.px(px(16.))
			.py(px(9.))
			.children(commands)
	}
}

impl Render for Panel {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let tab = self.tab(cx);
		let inside = self.state.read(cx).inside(self.bot);
		if tab == Tab::Browser {
			self.page
				.update(cx, |page, cx| page.set_corners(px(12.), cx));
		}
		let content = match (tab, &inside.browser) {
			(Tab::Browser, Some(browser)) => div()
				.size_full()
				.flex()
				.flex_col()
				.child(browser::bar(self.bot, browser, &self.state, cx))
				.child(
					div()
						.flex_1()
						.min_h_0()
						.overflow_hidden()
						.rounded_b(px(12.))
						.child(self.page.clone()),
				)
				.into_any_element(),
			(Tab::Jobs, _) => self.jobs.clone().into_any_element(),
			(Tab::Terminal, _) => self.terminal(cx).into_any_element(),
			_ => self.profile.clone().into_any_element(),
		};
		pane(false, cx)
			.size_full()
			.child(self.bar(cx))
			.child(div().flex_1().min_h_0().child(content))
	}
}
