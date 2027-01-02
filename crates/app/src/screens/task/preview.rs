//! The project running as the task leaves it, beside the conversation.

use std::sync::Arc;

use astreo_engine::{
	Command, TaskId,
	browser::{Page, Trouble, Viewport},
	web::{Run, Web, WebCommand, WebStage, WebTrouble},
};
use astreo_ui::{
	ActiveTheme, ButtonKind, Field, FieldEvent, HintAlign, HintSide, IconName, MenuItem, TextExt,
	button, dot, field_area, hint, icon, icon_button, menu, menu_item,
};
use gpui::{
	AnyElement, App, BoxShadow, Context, Corners, Div, Entity, FocusHandle, Focusable, Pixels,
	Render, Role, SharedString, Stateful, Subscription, Window, div, prelude::*, px,
};

use crate::{
	AppState, Changed,
	actions::{PAGE_BAR, PageAddress},
	browser::{Fit, PageEvent, PageView, address_in_two},
	text::{browser as page_text, preview as text},
};

/// What the page has before its place is known.
const FIRST: Viewport = Viewport {
	width: 720,
	height: 800,
	phone: false,
	dark: true,
};

pub struct Preview {
	task: TaskId,
	state: Entity<AppState>,
	page: Option<(Entity<PageView>, Subscription)>,
	phone: bool,
	in_sight: bool,
	/// Nothing is below it in the panel.
	is_last: bool,
	/// The person is writing where to go.
	address: Option<Writing>,
	/// The person is writing what starts the web.
	run: Option<Writing>,
	focus: FocusHandle,
	_subscriptions: [Subscription; 2],
}

struct Writing {
	field: Entity<Field>,
	/// It could not be read.
	wrong: bool,
	_subscriptions: [Subscription; 2],
}

impl Focusable for Preview {
	fn focus_handle(&self, cx: &App) -> FocusHandle {
		match &self.page {
			Some((page, _)) => page.focus_handle(cx),
			None => self.focus.clone(),
		}
	}
}

impl Preview {
	pub fn new(
		task: TaskId,
		state: Entity<AppState>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let subscriptions = [
			cx.subscribe_in(&state, window, move |this, _, event, window, cx| {
				if matches!(event, Changed::Web(id) if *id == task) {
					this.follow(window, cx);
				}
			}),
			cx.observe_window_activation(window, |_, _, cx| cx.notify()),
		];
		state.read(cx).send(Command::Web(task, WebCommand::Look));
		let mut this = Self {
			task,
			state,
			page: None,
			phone: false,
			in_sight: true,
			is_last: true,
			address: None,
			run: None,
			focus: cx.focus_handle(),
			_subscriptions: subscriptions,
		};
		this.follow(window, cx);
		this
	}

	fn web(&self, cx: &App) -> Arc<Web> {
		self.state.read(cx).web(self.task)
	}

	pub fn page(&self) -> Option<&Entity<PageView>> {
		self.page.as_ref().map(|(page, _)| page)
	}

	/// Shows the page there is now, which is another each time the web is turned on.
	fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let now = self.web(cx).page.clone();
		let shown = self.page().map(|view| view.read(cx).page().clone());
		if now.as_ref().map(Arc::as_ptr) != shown.as_ref().map(Arc::as_ptr) {
			self.address = None;
			self.page = now.map(|page| self.show(page, window, cx));
		}
		if !matches!(self.web(cx).stage, WebStage::Off | WebStage::Failed(_)) {
			self.run = None;
		}
		cx.notify();
	}

	fn show(
		&self,
		page: Arc<Page>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> (Entity<PageView>, Subscription) {
		let view = cx.new(|cx| {
			let mut view = PageView::new(page, window, cx);
			view.set_fit(self.fit(), cx);
			view.set_corners(self.corners());
			view.set_in_sight(self.in_sight, cx);
			view
		});
		let subscription = cx.subscribe(&view, |this, _, event, cx| {
			if let PageEvent::Said {
				pointed,
				address,
				text,
			} = event
			{
				let (pointed, address, text) = (pointed.clone(), address.clone(), text.clone());
				this.tell(
					WebCommand::Say {
						pointed,
						address,
						text,
					},
					cx,
				);
			}
			cx.notify();
		});
		(view, subscription)
	}

	fn fit(&self) -> Fit {
		if self.phone { Fit::Phone } else { Fit::Fill }
	}

	/// Those of the panel, when it fills it down to the bottom.
	fn corners(&self) -> Corners<Pixels> {
		let bottom = if self.is_last { px(12.) } else { px(0.) };
		Corners {
			bottom_left: bottom,
			bottom_right: bottom,
			..Corners::default()
		}
	}

	pub fn set_last(&mut self, is_last: bool, cx: &mut Context<Self>) {
		self.is_last = is_last;
		let corners = self.corners();
		if let Some((page, _)) = &self.page {
			page.update(cx, |page, cx| {
				page.set_corners(corners);
				cx.notify();
			});
		}
	}

	pub fn set_in_sight(&mut self, in_sight: bool, cx: &mut Context<Self>) {
		self.in_sight = in_sight;
		if let Some((page, _)) = &self.page {
			page.update(cx, |page, cx| page.set_in_sight(in_sight, cx));
		}
	}

	fn tell(&self, command: WebCommand, cx: &App) {
		self.state.read(cx).send(Command::Web(self.task, command));
	}

	/// Turns the web on, with what was chosen for the project or with this.
	fn start(&mut self, run: Option<Run>, window: &mut Window, cx: &mut Context<Self>) {
		self.run = None;
		let scale = window.scale_factor();
		let view = Viewport {
			dark: cx.theme().is_dark,
			..FIRST
		};
		self.tell(WebCommand::Start { run, scale, view }, cx);
		cx.notify();
	}

	fn stop(&mut self, cx: &mut Context<Self>) {
		self.tell(WebCommand::Stop, cx);
	}

	fn write_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let (Some((page, _)), WebStage::On(served)) = (&self.page, &self.web(cx).stage) else {
			return;
		};
		let now = page.read(cx).sight().address.clone();
		let text = path_in(&now, &served.address).unwrap_or(&now).to_owned();
		let field = cx.new(|cx| {
			let mut field = Field::new(window, cx)
				.label(page_text::address(cx))
				.text_to_edit(&text)
				.enter_sends();
			field.select_all(window, cx);
			field
		});
		self.address = Some(self.hear(field, window, cx, |this, window, cx| {
			this.go(window, cx);
		}));
		cx.notify();
	}

	/// Takes what is written in a field to `done`, and forgets it when the person leaves it.
	fn hear(
		&self,
		field: Entity<Field>,
		window: &mut Window,
		cx: &mut Context<Self>,
		done: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
	) -> Writing {
		let focus = field.focus_handle(cx);
		window.focus(&focus, cx);
		let subscriptions = [
			cx.subscribe_in(
				&field,
				window,
				move |this, _, event, window, cx| match event {
					FieldEvent::Sent => done(this, window, cx),
					FieldEvent::Cancelled => this.stop_writing(window, cx),
					_ => {}
				},
			),
			cx.on_blur(&focus, window, |this, window, cx| {
				// Another window is not another place to write.
				if window.is_window_active() {
					this.address = None;
					cx.notify();
				}
			}),
		];
		Writing {
			field,
			wrong: false,
			_subscriptions: subscriptions,
		}
	}

	fn stop_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		(self.address, self.run) = (None, None);
		window.focus(&self.focus_handle(cx), cx);
		cx.notify();
	}

	fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let WebStage::On(served) = &self.web(cx).stage else {
			return;
		};
		let (Some((page, _)), Some(writing)) = (&self.page, &mut self.address) else {
			return;
		};
		let to = address(&writing.field.read(cx).text(), &served.address);
		if page.read(cx).page().go(&to).is_err() {
			writing.wrong = true;
			cx.notify();
			return;
		}
		self.stop_writing(window, cx);
	}

	fn write_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let text = self.web(cx).runs.first().map(Run::to_string);
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.label(text::command(cx))
				.placeholder(text::command_example(cx))
				.text_to_edit(&text.unwrap_or_default())
				.enter_sends()
		});
		self.run = Some(self.hear(field, window, cx, |this, window, cx| {
			this.start_written(window, cx);
		}));
		cx.notify();
	}

	fn start_written(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let Some(writing) = &mut self.run else {
			return self.start(None, window, cx);
		};
		let text = writing.field.read(cx).text();
		let known = self
			.state
			.read(cx)
			.web(self.task)
			.runs
			.iter()
			.find(|run| run.to_string() == text)
			.cloned();
		match known.or_else(|| Run::read(&text)) {
			Some(run) => self.start(Some(run), window, cx),
			None => {
				writing.wrong = true;
				cx.notify();
			}
		}
	}

	/// What can be started, and writing another.
	fn choices(&self, on: bool, cx: &mut Context<Self>) -> Vec<MenuItem> {
		let this = cx.entity();
		let runs = self.web(cx).runs.clone();
		let several = runs.len() > 1;
		let mut items: Vec<_> = runs
			.into_iter()
			.take(8)
			.enumerate()
			.map(|(ix, run)| {
				let (this, name) = (this.clone(), run_name(&run));
				menu_item(name, move |window, cx| {
					this.update(cx, |this, cx| this.start(Some(run.clone()), window, cx));
				})
				.chosen(several && ix == 0)
			})
			.collect();
		let write = this.clone();
		items.push(menu_item(text::other(cx), move |window, cx| {
			write.update(cx, |this, cx| {
				this.stop(cx);
				this.write_run(window, cx);
			});
		}));
		if on {
			items.push(menu_item(text::turn_off(cx), move |_, cx| {
				this.update(cx, |this, cx| this.stop(cx));
			}));
		}
		items
	}

	/// What it adds to the bar of the panel.
	pub fn tools(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
		let WebStage::On(served) = &self.web(cx).stage else {
			return None;
		};
		// Its address is only of the computer where it runs.
		if self.state.read(cx).is_device() {
			return None;
		}
		let now = self.page()?.read(cx).sight().address.clone();
		let outside = served.outside.as_ref()?;
		let to = format!("{outside}{}", path_in(&now, &served.address).unwrap_or("/"));
		Some(
			div().id("open-outside-tool").child(
				icon_button("open-outside", IconName::Open, page_text::open_outside(cx))
					.size(26., 13.)
					.radius(6.)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(move |_, _, cx| cx.open_url(&to)),
			),
		)
	}

	/// Whether there is a page, so that there is something to put beside another thing.
	pub fn is_on(&self) -> bool {
		self.page.is_some()
	}

	fn bar(&self, address: &str, view: &Entity<PageView>, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let sight = view.read(cx).sight().clone();
		let page = view.read(cx).page().clone();
		let (pointing, phone) = (view.read(cx).is_pointing(), self.phone);
		let tool = |id, glyph, name| {
			icon_button(id, glyph, name)
				.size(26., 13.)
				.radius(7.)
				.color(theme.text_2)
				.hint(HintSide::Below, HintAlign::Left)
		};
		let goes = |can: bool| {
			if can {
				theme.text_2
			} else {
				theme.text_3.opacity(0.5)
			}
		};
		let back = {
			let page = page.clone();
			tool("page-back", IconName::ChevronLeft, page_text::back(cx))
				.color(goes(sight.can_go_back || !sight.can_go_forward))
				.on_click(move |_, _, _| page.back())
		};
		let forward = sight.can_go_forward.then(|| {
			let page = page.clone();
			tool(
				"page-forward",
				IconName::ChevronRight,
				page_text::forward(cx),
			)
			.on_click(move |_, _, _| page.forward())
		});
		let reload = if sight.loading {
			tool("page-stop", IconName::Close, page_text::stop_loading(cx))
				.on_click(move |_, _, _| page.stop_loading())
		} else {
			tool("page-reload", IconName::Reload, page_text::reload(cx))
				.on_click(move |_, _, _| page.reload())
		};
		div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(4.))
			.h(px(37.))
			.px(px(6.))
			.border_b_1()
			.border_color(theme.line_1)
			.child(back)
			.children(forward)
			.child(reload)
			.child(self.address(address, &sight.address, cx))
			.child(
				icon_button("point", IconName::Pointer, page_text::point(cx))
					.size(26., 14.)
					.radius(6.)
					.when(pointing, |tool| {
						tool.background(theme.accent_soft).color(theme.accent_ink)
					})
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(cx.listener(|this, _, window, cx| this.toggle_pointing(window, cx))),
			)
			.child(
				icon_button("as-phone", IconName::Phone, page_text::as_phone(cx))
					.size(26., 13.)
					.radius(6.)
					.selected(phone)
					.hint(HintSide::Below, HintAlign::Right)
					.on_click(cx.listener(|this, _, _, cx| {
						this.phone = !this.phone;
						let fit = this.fit();
						if let Some((page, _)) = &this.page {
							page.update(cx, |page, cx| page.set_fit(fit, cx));
						}
						cx.notify();
					})),
			)
	}

	fn toggle_pointing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let WebStage::On(served) = &self.web(cx).stage else {
			return;
		};
		let folder = served.folder.clone();
		if let Some((page, _)) = &self.page {
			page.update(cx, |page, cx| {
				if page.is_pointing() {
					page.stop_pointing(window, cx);
				} else {
					page.start_pointing(folder, window, cx);
				}
			});
		}
	}

	/// Where the page is, which the person can change.
	fn address(&self, own: &str, now: &str, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let box_ = div()
			.flex_1()
			.min_w_0()
			.flex()
			.items_center()
			.gap(px(7.))
			.h(px(26.))
			.px(px(10.))
			.rounded(px(7.))
			.bg(theme.fill_1)
			.text_color(theme.text_2);
		let ring = |color| {
			vec![
				BoxShadow::new(px(0.), px(0.), color)
					.spread_radius(px(1.))
					.inset(),
			]
		};
		if let Some(writing) = &self.address {
			let color = if writing.wrong {
				theme.bad
			} else {
				theme.accent
			};
			return field_area(&writing.field, cx)
				.flex_1()
				.min_w_0()
				.flex()
				.items_center()
				.h(px(26.))
				.px(px(10.))
				.rounded(px(7.))
				.bg(theme.fill_1)
				.shadow(ring(color))
				.type_size(13., 19.)
				.text_color(theme.text_1)
				.child(div().flex_1().min_w_0().child(writing.field.clone()))
				.into_any_element();
		}
		let (name, rest) = match path_in(now, own) {
			Some(path) => (self.name(cx), path.to_owned()),
			None => address_in_two(now),
		};
		let state = menu(
			"web-state",
			text::web(cx),
			hint("web-state-hint", text::web(cx))
				.side(HintSide::Below)
				.align(HintAlign::Left)
				.child(
					div()
						.flex()
						.items_center()
						.h(px(20.))
						.child(dot(theme.ok, 6.)),
				),
		)
		.by_keyboard()
		.items(self.choices(true, cx));
		box_.shadow(ring(theme.line_1))
			.child(state)
			.child(
				div()
					.id("address")
					.role(Role::Button)
					.aria_label(page_text::address(cx))
					.tab_index(0)
					.cursor_text()
					.flex_1()
					.min_w_0()
					.h_full()
					.flex()
					.items_center()
					.gap(px(7.))
					.on_click(cx.listener(|this, _, window, cx| this.write_address(window, cx)))
					.child(div().flex_none().max_w_full().truncate().child(name))
					.child(
						div()
							.flex_1()
							.min_w_0()
							.truncate()
							.text_color(theme.text_3)
							.child(if rest == "/" { String::new() } else { rest }),
					),
			)
			.into_any_element()
	}

	/// The web of a task is called as its branch and its project.
	fn name(&self, cx: &App) -> String {
		let world = self.state.read(cx).world.clone();
		let task = world.task(self.task);
		let project = task.and_then(|task| world.project(task.project));
		let branch = task.and_then(|task| task.branch.as_deref());
		[branch, project.map(|project| project.name.as_str())]
			.into_iter()
			.flatten()
			.map(|name| {
				let last = name.rsplit('/').next().unwrap_or(name);
				last.to_lowercase().replace(char::is_whitespace, "-")
			})
			.collect::<Vec<_>>()
			.join(".")
	}

	/// What there is instead of a page.
	fn without_page(&self, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let web = self.web(cx);
		let start = |name: &'static str, cx: &mut Context<Self>| {
			button("start-web", name)
				.kind(ButtonKind::Main)
				.height(32.)
				.on_click(cx.listener(|this, _, window, cx| this.start_written(window, cx)))
		};
		let (title, rest): (SharedString, Vec<AnyElement>) = match &web.stage {
			WebStage::Off | WebStage::On(_) => {
				let chip = (self.run.is_none() && web.runs.len() > 1)
					.then(|| self.choice(&web.runs[0], cx).mt(px(12.)).into_any_element());
				let field = self
					.run
					.as_ref()
					.map(|writing| self.command(writing, cx).mt(px(16.)).into_any_element());
				let button = div().mt(px(16.)).child(start(text::turn_on(cx), cx));
				(
					text::is_off(cx).into(),
					field
						.into_iter()
						.chain([button.into_any_element()])
						.chain(chip)
						.collect(),
				)
			}
			WebStage::Starting { run, said } => {
				let line = div()
					.mt(px(6.))
					.max_w_full()
					.h(px(18.))
					.mono()
					.type_size(12., 18.)
					.truncate()
					.text_color(theme.text_3)
					.child(if said.trim().is_empty() {
						run.to_string()
					} else {
						said.trim().to_owned()
					});
				let stop = div().mt(px(14.)).child(
					button("stop-web", text::stop(cx))
						.height(32.)
						.on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
				);
				(
					text::starting(cx).into(),
					vec![line.into_any_element(), stop.into_any_element()],
				)
			}
			WebStage::Failed(trouble) => {
				let (what, detail) = text::say(trouble, self.state.read(cx).now, cx);
				let detail = detail.map(|detail| {
					div()
						.mt(px(6.))
						.max_w(px(420.))
						.type_size(13., 19.)
						.text_color(theme.text_3)
						.child(detail)
						.into_any_element()
				});
				let lines = match trouble {
					WebTrouble::Ended { said } if !said.is_empty() => {
						Some(last_lines(said, cx).into_any_element())
					}
					_ => None,
				};
				// Another command can only change what has to do with it.
				let of_command = matches!(
					trouble,
					WebTrouble::NothingToRun
						| WebTrouble::NoProgram(_)
						| WebTrouble::Start(_)
						| WebTrouble::Ended { .. }
				);
				let field = match &self.run {
					Some(writing) => Some(self.command(writing, cx).mt(px(16.))),
					None if of_command => Some(
						div().mt(px(16.)).child(
							button("write-run", self.run_label(&web.runs, cx))
								.height(32.)
								.on_click(
									cx.listener(|this, _, window, cx| this.write_run(window, cx)),
								),
						),
					),
					None => None,
				};
				let can = !matches!(trouble, WebTrouble::NothingToRun) || self.run.is_some();
				let again = can.then(|| {
					let again = start(text::try_again(cx), cx);
					div().mt(px(10.)).child(again).into_any_element()
				});
				(
					what.into(),
					detail
						.into_iter()
						.chain(lines)
						.chain(field.map(IntoElement::into_any_element))
						.chain(again)
						.collect(),
				)
			}
		};
		div()
			.size_full()
			.flex()
			.flex_col()
			.items_center()
			.justify_center()
			.px(px(30.))
			.pb(px(26.))
			.child(window_drawing(cx))
			.child(
				div()
					.mt(px(20.))
					.type_size(15., 22.)
					.weight(500.)
					.text_center()
					.child(title),
			)
			.children(rest)
	}

	fn run_label(&self, runs: &[Run], cx: &App) -> SharedString {
		match runs.first() {
			Some(run) => run_name(run),
			None => text::write_command(cx).into(),
		}
	}

	/// What starts it, when there is more than one way.
	fn choice(&self, run: &Run, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		div().flex().child(
			menu(
				"runs",
				text::command(cx),
				div()
					.id("run")
					.flex()
					.items_center()
					.gap(px(6.))
					.h(px(26.))
					.px(px(8.))
					.rounded(px(6.))
					.mono()
					.type_size(12., 18.)
					.text_color(theme.text_3)
					.hover(|style| style.bg(theme.fill_1).text_color(theme.text_2))
					.child(run_name(run))
					.child(icon(IconName::ChevronDown).size(12.)),
			)
			.by_keyboard()
			.items(self.choices(false, cx)),
		)
	}

	fn command(&self, writing: &Writing, cx: &App) -> Div {
		let theme = cx.theme();
		let color = if writing.wrong {
			theme.bad
		} else {
			theme.accent
		};
		div().w(px(320.)).max_w_full().child(
			field_area(&writing.field, cx)
				.flex()
				.items_center()
				.h(px(32.))
				.px(px(10.))
				.rounded(px(8.))
				.bg(theme.fill_1)
				.shadow(vec![
					BoxShadow::new(px(0.), px(0.), color)
						.spread_radius(px(1.))
						.inset(),
				])
				.mono()
				.type_size(12.5, 19.)
				.child(div().flex_1().min_w_0().child(writing.field.clone())),
		)
	}

	/// The browser closed by itself, with the server still on.
	fn browser_gone(&self, cx: &mut Context<Self>) -> Div {
		div()
			.size_full()
			.flex()
			.flex_col()
			.items_center()
			.justify_center()
			.pb(px(26.))
			.child(window_drawing(cx))
			.child(
				div()
					.mt(px(20.))
					.type_size(15., 22.)
					.weight(500.)
					.child(text::browser_gone(cx)),
			)
			.child(
				div().mt(px(16.)).child(
					button("open-again", text::open_again(cx))
						.kind(ButtonKind::Main)
						.height(32.)
						.on_click(cx.listener(|this, _, window, cx| this.start(None, window, cx))),
				),
			)
	}
}

impl Render for Preview {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let all = div()
			.track_focus(&self.focus)
			.key_context(PAGE_BAR)
			.on_action(cx.listener(|this, _: &PageAddress, window, cx| {
				this.write_address(window, cx);
			}))
			.size_full()
			.flex()
			.flex_col();
		let web = self.web(cx);
		let (WebStage::On(served), Some((page, _))) = (&web.stage, &self.page) else {
			return all.child(self.without_page(cx));
		};
		if page.read(cx).sight().trouble == Some(Trouble::Ended) {
			return all.child(self.browser_gone(cx));
		}
		all.child(self.bar(&served.address, page, cx)).child(
			div()
				.flex_1()
				.min_h_0()
				.overflow_hidden()
				.rounded_b(px(12.))
				.child(page.clone()),
		)
	}
}

/// A window with nothing in it.
fn window_drawing(cx: &App) -> Div {
	let theme = cx.theme();
	let line = theme.line_2;
	div()
		.flex_none()
		.w(px(190.))
		.h(px(112.))
		.rounded(px(10.))
		.shadow(vec![
			BoxShadow::new(px(0.), px(0.), line)
				.spread_radius(px(1.5))
				.inset(),
		])
		.flex()
		.flex_col()
		.child(
			div()
				.flex()
				.gap(px(5.))
				.py(px(9.))
				.px(px(10.))
				.children([0, 1, 2].map(|_| dot(line, 6.))),
		)
		.child(div().h(px(1.5)).bg(line))
		.child(
			div()
				.flex_1()
				.pt(px(0.5))
				.flex()
				.items_center()
				.justify_center()
				.child(icon(IconName::Globe).size(24.).color(theme.text_3)),
		)
}

/// The last a program said before it ended.
fn last_lines(said: &[String], cx: &App) -> Stateful<Div> {
	const SHOWN: usize = 8;
	let theme = cx.theme();
	let last = &said[said.len().saturating_sub(SHOWN)..];
	div()
		.id("said")
		.mt(px(14.))
		.w(px(460.))
		.max_w_full()
		.max_h(px(168.))
		.overflow_y_scroll()
		.px(px(12.))
		.py(px(9.))
		.rounded(px(8.))
		.bg(theme.fill_1)
		.mono()
		.type_size(12., 18.)
		.text_color(theme.text_2)
		.children(last.iter().map(|line| div().w_full().child(line.clone())))
}

fn run_name(run: &Run) -> SharedString {
	const LONGEST: usize = 56;
	let mut name = run.to_string();
	if !run.folder.is_empty() {
		name = format!("{}: {name}", run.folder);
	}
	if name.chars().count() > LONGEST {
		name = name.chars().take(LONGEST).chain(['…']).collect();
	}
	name.into()
}

/// What an address says after the one of the server, if it is of it.
fn path_in<'a>(address: &'a str, server: &str) -> Option<&'a str> {
	let path = address.strip_prefix(server)?;
	match path.chars().next() {
		None => Some("/"),
		Some('/' | '?' | '#') => Some(path),
		_ => None,
	}
}

/// Where what the person wrote goes: a path of the server, or an address with or without its
/// beginning.
fn address(written: &str, server: &str) -> String {
	let written = written.trim();
	if written.is_empty() {
		return server.to_owned();
	}
	if written.starts_with(['/', '?', '#']) {
		return format!("{server}{written}");
	}
	if written.contains("://") {
		return written.to_owned();
	}
	let host = written.split(['/', '?', '#']).next().unwrap_or_default();
	let name = host.split(':').next().unwrap_or_default();
	let is_near = name == "localhost" || name.ends_with(".localhost") || name.starts_with("127.");
	if is_near {
		format!("http://{written}")
	} else if name.contains('.') && !name.contains(char::is_whitespace) {
		format!("https://{written}")
	} else {
		format!("{server}/{written}")
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const SERVER: &str = "http://localhost:5173";

	#[test]
	fn what_is_written_goes_where_it_says() {
		for (written, goes) in [
			(
				"/recetas/gazpacho",
				"http://localhost:5173/recetas/gazpacho",
			),
			("recetas", "http://localhost:5173/recetas"),
			("?q=ajo", "http://localhost:5173?q=ajo"),
			("", SERVER),
			("localhost:3000/x", "http://localhost:3000/x"),
			("example.com/a?b", "https://example.com/a?b"),
			("https://example.com", "https://example.com"),
		] {
			assert_eq!(address(written, SERVER), goes, "{written}");
		}
	}

	#[test]
	fn another_port_is_another_server() {
		assert_eq!(
			path_in("http://localhost:5173/a?b#c", SERVER),
			Some("/a?b#c")
		);
		assert_eq!(path_in("http://localhost:5173", SERVER), Some("/"));
		assert_eq!(path_in("http://localhost:51730/a", SERVER), None);
		assert_eq!(path_in("https://example.com/", SERVER), None);
	}
}
