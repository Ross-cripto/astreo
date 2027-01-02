//! The accounts of the person, who does each part of the work and how Astreo behaves.

use astreo_engine::{
	Account, Command, Duty, Effort, ModelChoice, Opens, Other, Role as Work, Roles, Service,
	Settings, Signing,
};
use astreo_ui::{
	ActiveTheme, AgentMark, HintAlign, HintSide, IconName, ServiceMark, TextExt, agent_mark,
	button, choice, dashes, dot, edge, form_box, form_row, icon, icon_button, level_bars, menu,
	menu_item, section, service_mark, spot, stepper,
};
use gpui::{
	AnyElement, App, ClipboardItem, Context, Div, Entity, Render, Role, SharedString, Subscription,
	Window, div, prelude::*, px,
};

use super::{changes, follow, page, sends};
use crate::{
	AppState,
	actions::About,
	keys,
	look::mark,
	menus,
	text::{self, Language, app, settings as words},
};

const SEND: &str = "field::Send";
const SEND_HELD: &str = "secondary-enter";
const MOST_DAYS: u32 = 30;
/// Where GitHub asks for the code of a sign-in.
const CODE_PAGE: &str = "https://github.com/login/device";

pub(super) struct GeneralPage {
	state: Entity<AppState>,
	_subscription: Subscription,
}

impl GeneralPage {
	pub(super) fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		Self {
			_subscription: follow(&state, cx),
			state,
		}
	}

	fn accounts(&self, cx: &App) -> Option<impl IntoElement + use<>> {
		let computer = &self.state.read(cx).computer;
		let signing = computer.signing_in.as_ref();
		if computer.accounts.is_empty() && computer.others.is_empty() && signing.is_none() {
			return None;
		}
		let can_add = signing.is_none() && !computer.others.is_empty();
		let cards = div()
			.flex()
			.gap(px(10.))
			.children(
				computer
					.accounts
					.iter()
					.map(|account| self.account(account, cx)),
			)
			.children(signing.map(|signing| self.signing(signing, cx)))
			.children(can_add.then(|| self.add_account(&computer.others, cx)));
		Some(section(words::accounts(cx)).child(cards))
	}

	fn account(&self, account: &Account, cx: &App) -> AnyElement {
		let theme = cx.theme();
		let (service, name) = (account.service, account.service.name());
		let group = SharedString::from(format!("account-{name}"));
		let out = words::sign_out(name, cx);
		let cross = |shown: bool| {
			div()
				.flex()
				.items_center()
				.justify_center()
				.size(px(28.))
				.rounded(px(7.))
				.text_color(theme.text_2)
				.when(!shown, |cross| {
					cross
						.opacity(0.)
						.group_hover(group.clone(), |style| style.opacity(1.))
				})
				.hover(|style| style.bg(theme.fill_1).text_color(theme.text_1))
				.when(shown, |cross| cross.bg(theme.fill_1))
				.child(icon(IconName::Close).size(13.))
		};
		let sign_out = menu(("sign-out", service as usize), out.clone(), cross(false))
			.trigger_when_open(cross(true))
			.roomy()
			.width(0.)
			.place(HintSide::Below, HintAlign::Right)
			.item(
				menu_item(
					out,
					sends(&self.state, move || Command::Disconnect(service)),
				)
				.danger(),
			);
		let plan = account.plan.as_deref().map(|plan| {
			div()
				.small()
				.text_color(theme.text_3)
				.truncate()
				.child(capitalised(plan))
		});
		card(service, cx)
			.group(group.clone())
			.child(
				div()
					.absolute()
					.top(px(16.))
					.right(px(16.))
					.group_hover(group, |style| style.opacity(0.))
					.child(dot(theme.ok, 7.)),
			)
			.child(div().absolute().top(px(6.)).right(px(6.)).child(sign_out))
			.child(
				div()
					.mt_auto()
					.flex()
					.items_baseline()
					.gap(px(7.))
					.child(
						div()
							.weight(600.)
							// Beside smaller letters, browsers round its line up.
							.when(plan.is_some(), |name| name.relative().top(px(-0.5)))
							.child(name),
					)
					.children(plan),
			)
			.into_any_element()
	}

	/// An account that waits for the person to finish in the browser.
	fn signing(&self, signing: &Signing, cx: &App) -> AnyElement {
		let theme = cx.theme();
		let cancel = sends(&self.state, || Command::StopConnecting);
		let cancel = icon_button("cancel-sign-in", IconName::Close, words::cancel(cx))
			.size(28., 13.)
			.hint(HintSide::Below, HintAlign::Right)
			.on_click(move |_, window, cx| cancel(window, cx));
		let wait = match signing.code.clone() {
			Some(code) => {
				let copied = code.clone();
				astreo_ui::hint("copy-code", words::copy_code(cx))
					.side(HintSide::Above)
					.align(HintAlign::Left)
					.child(
						div()
							.id("code")
							.role(Role::Button)
							.aria_label(words::copy_code(cx))
							.tab_index(0)
							.mono()
							.weight(600.)
							.rounded(px(4.))
							.focus_visible(|style| style.shadow(edge(theme.accent)))
							.flex()
							.items_center()
							.gap(px(6.))
							.child(code)
							.child(icon(IconName::Open).size(12.))
							.on_click(move |_, _, cx| {
								cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
								cx.open_url(CODE_PAGE);
							}),
					)
					.into_any_element()
			}
			None => div()
				.small()
				.text_color(theme.text_3)
				.child(words::finish_in_browser(cx))
				.into_any_element(),
		};
		card(signing.service, cx)
			.child(div().absolute().top(px(6.)).right(px(6.)).child(cancel))
			.child(div().mt_auto().child(wait))
			.into_any_element()
	}

	fn add_account(&self, others: &[Other], cx: &App) -> AnyElement {
		let theme = cx.theme();
		let face = |open: bool| {
			div()
				.flex()
				.items_center()
				.justify_center()
				.size(px(92.))
				.relative()
				.rounded(px(10.))
				.text_color(if open { theme.text_1 } else { theme.text_2 })
				.when(open, |face| face.bg(theme.fill_1))
				.hover(|style| style.bg(theme.fill_1).text_color(theme.text_1))
				.child(dashes(10., theme.line_3))
				.child(icon(IconName::Plus).size(18.))
		};
		let items = others.iter().map(|other| {
			let service = other.service;
			let state = self.state.clone();
			let installed = other.installed;
			let item = menu_item(service.name(), move |_, cx| {
				if installed {
					state.read(cx).send(Command::Connect(service));
				} else {
					cx.open_url(service.page());
				}
			})
			.start(service_icon(service, 14., cx));
			if installed {
				item
			} else {
				item.note(words::install(cx))
			}
		});
		menu("add-account", words::add_account(cx), face(false))
			.trigger_when_open(face(true))
			.roomy()
			.place(HintSide::Below, HintAlign::Right)
			.items(items)
			.into_any_element()
	}

	fn roles(&self, settings: &Settings, cx: &App) -> Option<impl IntoElement + use<>> {
		let state = self.state.read(cx);
		let models = &state.computer.models;
		if models.is_empty() {
			return None;
		}
		let roles = &settings.roles;
		let row = |icon_name, name, role, pick| self.role(icon_name, name, role, pick, models, cx);
		// A task is of one agent, and who plans it and who reviews it are of the same.
		let same: Vec<_> = (models.iter())
			.filter(|model| model.agent == roles.writes.agent)
			.cloned()
			.collect();
		let beside = |icon_name, name, duty, pick| {
			let role = roles.of(duty, roles.writes.agent)?;
			Some(self.role(icon_name, name, role, pick, &same, cx))
		};
		let rows = [
			beside(IconName::Tasks, words::plans(cx), Duty::Plans, |roles| {
				&mut roles.plans
			}),
			Some(row(
				IconName::Code,
				words::writes(cx),
				&roles.writes,
				|roles| &mut roles.writes,
			)),
			beside(IconName::Eye, words::reviews(cx), Duty::Reviews, |roles| {
				&mut roles.reviews
			}),
			(!state.world.bots.is_empty()).then(|| {
				row(IconName::Bot, words::bots(cx), &roles.bots, |roles| {
					&mut roles.bots
				})
			}),
		];
		let rows = form_box().rows(rows.into_iter().flatten());
		Some(section(words::who_does_what(cx)).child(rows))
	}

	fn role(
		&self,
		icon_name: IconName,
		name: &'static str,
		role: &Work,
		pick: fn(&mut Roles) -> &mut Work,
		models: &[ModelChoice],
		cx: &App,
	) -> Div {
		let theme = cx.theme();
		let level = Effort::ALL
			.iter()
			.position(|effort| *effort == role.effort)
			.unwrap_or_default();
		let levels = [
			words::low(cx),
			words::medium(cx),
			words::high(cx),
			words::very_high(cx),
			words::most(cx),
		];
		let bars = level_bars(
			SharedString::from(format!("effort-{name}")),
			words::effort_of(name, cx),
			level,
			levels.map(SharedString::from),
			changes(&self.state, {
				let role = role.clone();
				move |settings, level: usize| {
					*pick(&mut settings.roles) = Work {
						effort: Effort::ALL[level],
						..role.clone()
					};
				}
			}),
		);
		let model = model_name(role, models);
		let face = |open: bool| {
			div()
				.flex()
				.items_center()
				.gap(px(8.))
				.w(px(140.))
				.h(px(28.))
				.pl(px(10.))
				.pr(px(8.))
				.rounded(px(7.))
				.bg(if open { theme.fill_3 } else { theme.fill_2 })
				.hover(|style| style.bg(theme.fill_3))
				.child(agent_mark(mark(role.agent), 14., false, cx))
				.child(div().flex_1().min_w_0().truncate().child(model.clone()))
				.child(icon(IconName::ChevronDown).size(12.).color(theme.text_3))
		};
		let items = models.iter().enumerate().map(|(ix, model)| {
			let effort = role.effort;
			let choose = changes(&self.state, move |settings, (agent, model)| {
				*pick(&mut settings.roles) = Work {
					agent,
					model,
					effort,
				};
			});
			let (agent, id) = (model.agent, model.id.clone());
			let item = menu_item(model.name.clone(), move |window, cx| {
				choose((agent, id.clone()), window, cx);
			})
			.start(agent_mark(mark(model.agent), 14., false, cx))
			.chosen(model.agent == role.agent && model.id == role.model);
			let apart = ix > 0 && models[ix - 1].agent != model.agent;
			if apart { item.apart() } else { item }
		});
		let models = menu(
			SharedString::from(format!("model-{name}")),
			format!("{name}: {model}"),
			face(false),
		)
		.trigger_when_open(face(true))
		.roomy()
		.place(HintSide::Below, HintAlign::Right)
		.width(184.)
		.shift(6., -1.)
		.items(items);
		div()
			.flex()
			.items_center()
			.gap(px(18.))
			.px(px(14.))
			.py(px(9.))
			.relative()
			.child(spot(name))
			.child(icon(icon_name).size(15.).color(theme.text_3))
			.child(div().flex_1().min_w_0().ml(px(-6.)).truncate().child(name))
			.child(bars)
			.child(models)
	}

	fn astreo(&self, settings: &Settings, cx: &App) -> impl IntoElement + use<> {
		let state = &self.state;
		let opens = choice(
			"opens",
			words::when_it_opens(cx),
			[
				(Opens::LastPlace, words::where_you_were(cx).into()),
				(Opens::Home, words::home(cx).into()),
			],
			settings.opens,
			changes(state, |settings, opens| settings.opens = opens),
			cx,
		);
		// The person can have given it other keys in their page, and then it is neither.
		let sends_with = match settings.keys.get(SEND) {
			None => Some(false),
			Some(keys) => keys::alike(keys, SEND_HELD, cx).then_some(true),
		};
		let send = choice(
			"send-with",
			words::send_with(cx),
			[
				(Some(false), "⏎".into()),
				(Some(true), format!("{}⏎", keys::held()).into()),
			],
			sends_with,
			changes(state, |settings, held| {
				if held == Some(true) {
					settings.keys.insert(SEND.into(), SEND_HELD.into());
				} else {
					settings.keys.remove(SEND);
				}
			}),
			cx,
		);
		let days = settings.close_after_days;
		let close = stepper(
			"close-after",
			words::close_after(cx),
			words::days(days as usize, cx),
			(words::less(cx), words::more(cx)),
		)
		.width(50.)
		.when(days > 1, |stepper| {
			let less = changes(state, |settings, days| settings.close_after_days = days);
			stepper.less(move |window, cx| less(days - 1, window, cx))
		})
		.when(days < MOST_DAYS, |stepper| {
			let more = changes(state, |settings, days| settings.close_after_days = days);
			stepper.more(move |window, cx| more(days + 1, window, cx))
		});
		let language = choice(
			"language",
			words::language_(cx),
			[
				(Language::Spanish, "Español".into()),
				(Language::English, "English".into()),
			],
			text::language(cx),
			changes(state, |settings, language| {
				settings.language = match language {
					Language::Spanish => astreo_engine::Language::Es,
					Language::English => astreo_engine::Language::En,
				};
			}),
			cx,
		);
		section("Astreo").child(
			form_box()
				.row(form_row(words::when_it_opens(cx)).child(opens))
				.row(form_row(words::send_with(cx)).child(send))
				.row(form_row(words::close_after(cx)).child(close))
				.row(form_row(words::language_(cx)).child(language))
				.rows((!menus::HAS_BAR).then(|| {
					let version = app::version(env!("CARGO_PKG_VERSION"), cx);
					form_row(app::about(cx)).child(
						button("about", version)
							.on_click(|_, window, cx| window.dispatch_action(Box::new(About), cx)),
					)
				})),
		)
	}
}

pub(super) fn settings(state: &Entity<AppState>, cx: &App) -> Vec<SharedString> {
	let state = state.read(cx);
	let mut names = vec![];
	if !state.computer.accounts.is_empty() || !state.computer.others.is_empty() {
		names.push(words::accounts(cx));
	}
	if !state.computer.models.is_empty() {
		names.push(words::who_does_what(cx));
		names.extend([words::plans(cx), words::writes(cx), words::reviews(cx)]);
	}
	names.extend([
		words::when_it_opens(cx),
		words::send_with(cx),
		words::close_after(cx),
		words::language_(cx),
	]);
	if !menus::HAS_BAR {
		names.push(app::about(cx));
	}
	names.into_iter().map(SharedString::from).collect()
}

fn card(service: Service, cx: &App) -> Div {
	let theme = cx.theme();
	div()
		.relative()
		.flex_1()
		.min_w_0()
		.h(px(92.))
		.p(px(14.))
		.flex()
		.flex_col()
		.rounded(px(10.))
		.bg(theme.card)
		.shadow(edge(theme.line_1))
		.child(service_icon(service, 22., cx))
}

fn service_icon(service: Service, size: f32, cx: &App) -> AnyElement {
	match service {
		Service::Claude => agent_mark(AgentMark::Claude, size, false, cx).into_any_element(),
		Service::Codex => agent_mark(AgentMark::Codex, size, false, cx).into_any_element(),
		Service::GitHub => service_mark(ServiceMark::GitHub, size, cx).into_any_element(),
	}
}

/// What the person calls the model of a role, also when it is not among what can be chosen now.
pub fn model_name(role: &Work, models: &[ModelChoice]) -> String {
	let known = models
		.iter()
		.find(|model| model.agent == role.agent && model.id == role.model);
	match (known, &role.model) {
		(Some(model), _) => model.name.clone(),
		(None, Some(id)) => capitalised(id),
		(None, None) => crate::look::agent_name(role.agent).into(),
	}
}

/// «max» as «Max».
pub(super) fn capitalised(name: &str) -> String {
	let mut letters = name.chars();
	letters
		.next()
		.map(|first| first.to_uppercase().chain(letters).collect())
		.unwrap_or_default()
}

impl Render for GeneralPage {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let settings = self.state.read(cx).settings.clone();
		page(words::general(cx))
			.children(self.accounts(cx))
			.children(self.roles(&settings, cx))
			.child(self.astreo(&settings, cx))
	}
}
