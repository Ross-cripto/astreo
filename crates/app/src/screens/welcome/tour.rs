//! A walk through the app itself, with an example inside. It shows things and asks for nothing.

use std::{sync::Arc, time::Duration};

use astreo_engine::{BotId, Data, Engine, Origin, ProjectId, Update, sample};
use astreo_ui::{
	ActiveTheme, BotMotion, BotPlace, ButtonKind, FULL, HALF, IconName, LiveBot, TextExt, button,
	float, icon_button,
};
use gpui::{
	AnyElement, App, AvailableSpace, Bounds, BoxShadow, Context, Corners, Entity, EventEmitter,
	Pixels, Render, Rgba, Role, Size, StyleRefinement, Subscription, Task, Window, canvas, div,
	fill, point, prelude::*, px, size,
};

use super::{
	motion::{Clock, Glide, paint_again, soften},
	steps::AYUDANTE,
};
use crate::{
	AppState, Screen, Workspace,
	chrome::is_drawing,
	marks::{self, Mark},
	screens::task::PanelView,
	state::ProjectPage,
	text::{Language, language, welcome as text},
};

/// The person has seen it, or as much as they wanted.
pub struct Seen;

pub struct Tour {
	stops: Vec<Stop>,
	at: usize,
	/// The app it walks through: this same one, with the example and without anybody at the keys.
	behind: Entity<Workspace>,
	clock: Clock,
	bot: LiveBot,
	/// The left, top, width and height of what is pointed at, and the left and top of the card.
	glides: [Glide; 6],
	aim: Option<(Stop, Aim)>,
	/// When the screen behind last became another one.
	view_since: f32,
	still: bool,
	wake: Option<Task<()>>,
	_activation: Subscription,
}

impl EventEmitter<Seen> for Tour {}

/// What it stops at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
	Tasks,
	Composer,
	Changes,
	Audit,
	Bots,
	Guardrails,
	Ayudante,
}

/// The side of what is pointed at where the card goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
	Right,
	Left,
	Above,
}

/// What the app behind has to show.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
	Task,
	Audit,
	Bot,
	Harness,
}

/// Where everything goes, in pixels from the corner of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Aim {
	frame: Bounds<f32>,
	card: gpui::Point<f32>,
	bot: BotPlace,
}

const CARD: f32 = 356.;
const BOT: f32 = 62.;
const MOVES: f32 = 0.55;
const FADES: f32 = 0.35;
/// What is not pointed at, over any theme.
const DIM: Rgba = Rgba {
	r: 4. / 255.,
	g: 4. / 255.,
	b: 7. / 255.,
	a: 0.66,
};

impl Stop {
	const ALL: [Self; 7] = [
		Self::Tasks,
		Self::Composer,
		Self::Changes,
		Self::Audit,
		Self::Bots,
		Self::Guardrails,
		Self::Ayudante,
	];

	/// Whether the app has what it points at. One more goes here once its view has its mark.
	fn is_built(self) -> bool {
		!matches!(self, Self::Audit | Self::Bots)
	}

	fn side(self) -> Side {
		match self {
			Self::Tasks | Self::Ayudante => Side::Right,
			Self::Composer | Self::Bots => Side::Above,
			Self::Changes | Self::Audit | Self::Guardrails => Side::Left,
		}
	}

	fn view(self) -> View {
		match self {
			Self::Tasks | Self::Composer | Self::Changes | Self::Ayudante => View::Task,
			Self::Audit => View::Audit,
			Self::Bots => View::Bot,
			Self::Guardrails => View::Harness,
		}
	}

	fn words(self, cx: &App) -> (&'static str, &'static str) {
		match self {
			Self::Tasks => (text::your_tasks(cx), text::amber_ones(cx)),
			Self::Composer => (text::ask_here(cx), text::own_copy(cx)),
			Self::Changes => (text::read_changes(cx), text::answer_line(cx)),
			Self::Audit => (text::audit(cx), text::unchecked_first(cx)),
			Self::Bots => (text::bots_watch(cx), text::they_write(cx)),
			Self::Guardrails => (text::guardrails(cx), text::nobody_skips(cx)),
			Self::Ayudante => (text::i_stay_here(cx), text::ask_me(cx)),
		}
	}

	fn mark(self) -> Mark {
		match self {
			Self::Tasks => Mark::Tasks,
			Self::Composer => Mark::Composer,
			Self::Changes => Mark::Changes,
			Self::Audit => Mark::Audit,
			Self::Bots => Mark::Found,
			Self::Guardrails => Mark::Guardrails,
			Self::Ayudante => Mark::Bot,
		}
	}

	fn aim(
		self,
		place: Bounds<Pixels>,
		face: Option<Bounds<Pixels>>,
		card: f32,
		window: Size<Pixels>,
	) -> Aim {
		let (width, height) = (f32::from(window.width), f32::from(window.height));
		let side = self.side();
		let room = if side == Side::Right { 1. } else { 6. };
		let left = (f32::from(place.left()) - room).max(4.);
		let top = (f32::from(place.top()) - room).max(4.);
		let right = (f32::from(place.right()) + room).min(width - 4.);
		let bottom = (f32::from(place.bottom()) + room).min(height - 4.);
		// Ayudante stays where the one of the sidebar was, so its card needs no room for it.
		let (x, y) = match side {
			Side::Right if self == Self::Ayudante => (right + 16., top - 18.),
			Side::Right => (right + 46., top + 34.),
			Side::Left => {
				let middle = (bottom - top - card) / 2.;
				(left - CARD - 22., top + middle.clamp(0., 150.))
			}
			Side::Above => (left + 46., top - card - 22.),
		};
		let x = x.max(42.).min(width - CARD - 12.).round();
		let y = y.max(12.).min(height - card - 12.).round();
		let bot = match face {
			Some(face) => BotPlace {
				x: face.center().x.into(),
				y: face.center().y.into(),
				// The ball is 28 wide inside a face of 32.
				size: f32::from(face.size.width) * 0.875,
			},
			None => BotPlace {
				x,
				y: y + 42.,
				size: BOT,
			},
		};
		Aim {
			frame: Bounds::new(point(left, top), size(right - left, bottom - top)),
			card: point(x, y),
			bot,
		}
	}
}

impl Tour {
	pub fn new(state: &Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		marks::start(cx);
		cx.on_release(|_, cx| marks::stop(cx)).detach();
		let still = cx.reduce_motion();
		let mut bot = LiveBot::new(AYUDANTE, HALF);
		bot.set_still(still);
		let mut clock = Clock::default();
		clock.run(window.is_window_active());
		Self {
			stops: Stop::ALL
				.into_iter()
				.filter(|stop| stop.is_built() || is_drawing(cx))
				.collect(),
			at: 0,
			behind: example(state, window, cx),
			clock,
			bot,
			glides: [Glide::new(0., MOVES); 6],
			aim: None,
			view_since: 0.,
			still,
			wake: None,
			_activation: cx.observe_window_activation(window, |this, window, cx| {
				this.clock.run(window.is_window_active());
				cx.notify();
			}),
		}
	}

	fn stop(&self) -> Stop {
		self.stops[self.at]
	}

	fn is_last(&self) -> bool {
		self.at + 1 == self.stops.len()
	}

	pub fn next(&mut self, cx: &mut Context<Self>) {
		if self.is_last() {
			cx.emit(Seen);
		} else {
			self.go(self.at + 1, cx);
		}
	}

	pub fn back(&mut self, cx: &mut Context<Self>) {
		if self.at > 0 {
			self.go(self.at - 1, cx);
		}
	}

	pub fn skip(&mut self, cx: &mut Context<Self>) {
		cx.emit(Seen);
	}

	fn go(&mut self, at: usize, cx: &mut Context<Self>) {
		let before = self.stop().view();
		self.at = at;
		let stop = self.stop();
		if stop.view() != before {
			self.view_since = self.clock.now();
			self.show(stop.view(), cx);
		}
		// There is only one Ayudante: the one that arrives takes the place of the one there was.
		marks::send_away((stop == Stop::Ayudante).then_some(sample::AYUDANTE), cx);
		let sidebar = self.behind.read(cx).sidebar().clone();
		sidebar.update(cx, |_, cx| cx.notify());
		cx.notify();
	}

	fn show(&self, view: View, cx: &mut Context<Self>) {
		let behind = self.behind.read(cx);
		let (state, task) = (behind.state().clone(), behind.task(sample::PDF));
		let screen = match view {
			View::Task | View::Audit => Screen::Task(sample::PDF),
			View::Bot => Screen::Bot(sample::VIGIA),
			View::Harness => Screen::Project(sample::RECETARIO, ProjectPage::Harness),
		};
		state.update(cx, |state, cx| state.open(screen, cx));
		if let Some(task) = task {
			let panel = task.read(cx).panel().clone();
			let shown = if view == View::Audit {
				PanelView::Audit
			} else {
				PanelView::Changes
			};
			panel.update(cx, |panel, cx| panel.look_at(shown, cx));
		}
	}

	/// Points at what the stop is about, now that everything behind has its place.
	fn point(&mut self, card: f32, window: Size<Pixels>, now: f32, cx: &App) {
		let stop = self.stop();
		let world = &self.behind.read(cx).state().read(cx).world;
		let counts = |number| match stop {
			Stop::Tasks => world
				.project(ProjectId(number))
				.is_some_and(|project| project.origin == Origin::Own),
			Stop::Ayudante => BotId(number) == sample::AYUDANTE,
			_ => true,
		};
		let place = marks::place(stop.mark(), counts, cx)
			.unwrap_or(Bounds::new(point(px(0.), px(0.)), window));
		let face = (stop == Stop::Ayudante)
			.then(|| marks::place(Mark::BotFace, counts, cx))
			.flatten();
		let aim = stop.aim(place, face, card, window);
		if self.aim == Some((stop, aim)) {
			return;
		}
		let walks = self.aim.is_some_and(|(before, _)| before != stop);
		self.aim = Some((stop, aim));
		let Aim { frame, card, .. } = aim;
		let to = [
			frame.origin.x,
			frame.origin.y,
			frame.size.width,
			frame.size.height,
			card.x,
			card.y,
		];
		for (glide, to) in self.glides.iter_mut().zip(to) {
			if walks && !self.still {
				glide.go(to, now);
			} else {
				glide.jump(to);
			}
		}
		if walks {
			let spring = BotMotion::Spring {
				period: 0.75,
				damping: 0.74,
				seconds: 1.6,
			};
			self.bot.go(aim.bot, spring, now);
		} else {
			self.bot.stand(aim.bot);
		}
		let (across, down) = match stop.side() {
			_ if stop == Stop::Ayudante => (0., 0.),
			Side::Right => (-1., -0.1),
			Side::Left => (0.9, 0.),
			Side::Above => (0.25, 1.),
		};
		self.bot.look(across, down);
		let level = if stop == Stop::Ayudante { FULL } else { HALF };
		self.bot.fill(level, 1.4, now);
	}

	/// Another picture at once while something moves, and if not when the bot winks.
	fn go_on(&mut self, now: f32, window: &mut Window, cx: &mut Context<Self>) {
		self.wake = None;
		if self.still || !self.clock.runs() {
			return;
		}
		if self.glides.iter().any(|glide| glide.moves(now))
			|| now - self.view_since < FADES
			|| self.bot.moves(now)
		{
			paint_again(cx.entity_id(), window);
		} else if let Some(next) = self.bot.wakes_at() {
			let wait = Duration::from_secs_f32((next - now).max(0.));
			self.wake = Some(cx.spawn(async move |this, cx| {
				cx.background_executor().timer(wait).await;
				this.update(cx, |_, cx| cx.notify()).ok();
			}));
		}
	}

	/// How much of the screen behind is still to appear.
	fn cover(&self, now: f32) -> f32 {
		if self.still {
			0.
		} else {
			1. - soften((now - self.view_since) / FADES)
		}
	}

	fn card(&self, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		let (title, detail) = self.stop().words(cx);
		let (at, of) = (self.at + 1, self.stops.len());
		let dashes = (0..of).map(|dash| {
			div()
				.w(px(10.))
				.h(px(3.))
				.rounded(px(1.5))
				.bg(if dash < at {
					theme.accent
				} else {
					theme.fill_3
				})
		});
		let dashes = div()
			.id("steps")
			.role(Role::Image)
			.aria_label(text::tour_step(at, of, cx))
			.flex()
			.gap(px(3.))
			.mr_auto()
			.children(dashes);
		let buttons = if self.is_last() {
			div().child(
				button("start", text::begin(cx))
					.kind(ButtonKind::Main)
					.height(32.)
					.padding(14.)
					.corner(9.)
					.on_click(cx.listener(|this, _, _, cx| this.next(cx))),
			)
		} else {
			div()
				.flex()
				.gap(px(2.))
				.child(
					button("skip", text::skip(cx))
						.kind(ButtonKind::Bare)
						.height(32.)
						.padding(9.)
						.corner(9.)
						.on_click(cx.listener(|this, _, _, cx| this.skip(cx))),
				)
				.child(
					div().when(self.at == 0, |back| back.invisible()).child(
						icon_button("back", IconName::ChevronLeft, text::back(cx))
							.size(32., 14.)
							.on_click(cx.listener(|this, _, _, cx| this.back(cx))),
					),
				)
				.child(
					button("next", text::next(cx))
						.kind(ButtonKind::Main)
						.height(32.)
						.padding(13.)
						.on_click(cx.listener(|this, _, _, cx| this.next(cx))),
				)
		};
		float(cx)
			.id("tour")
			.role(Role::Dialog)
			.aria_label(text::tour(cx))
			.w(px(CARD))
			.pt(px(18.))
			.pr(px(16.))
			.pb(px(14.))
			.pl(px(if self.is_last() { 18. } else { 50. }))
			.rounded(px(16.))
			.text_color(theme.text_1)
			.sans()
			.child(
				div()
					.type_size(17., 23.)
					.weight(600.)
					.letter_spacing(-0.01)
					.child(title),
			)
			.child(
				div()
					.mt(px(3.))
					.type_size(14., 20.)
					.text_color(theme.text_2)
					.child(detail),
			)
			.child(
				div()
					.flex()
					.items_center()
					.gap(px(4.))
					.mt(px(16.))
					.child(dashes)
					.child(buttons),
			)
			.into_any_element()
	}

	fn paint(&self, now: f32, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
		let cover = self.cover(now);
		if cover > 0. {
			window.paint_quad(fill(bounds, cx.theme().page.opacity(cover)));
		}
		let [left, top, width, height, ..] = self.glides.map(|glide| px(glide.at(now)));
		let frame = Bounds::new(bounds.origin + point(left, top), size(width, height));
		// All there is around the frame, as far as the window reaches.
		let far = bounds.size.width + bounds.size.height;
		for (reach, color) in [(far, DIM.into()), (px(1.5), cx.theme().accent)] {
			window.paint_inset_shadows(
				frame.dilate(reach),
				Corners::all(px(12.) + reach),
				&[BoxShadow::new(px(0.), px(0.), color)
					.spread_radius(reach)
					.inset()],
			);
		}
	}
}

/// The app with the example, which nobody is going to change: what it asks for goes to an engine
/// with nothing in it that nobody listens to.
fn example(
	state: &Entity<AppState>,
	window: &mut Window,
	cx: &mut Context<Tour>,
) -> Entity<Workspace> {
	let now = state.read(cx).now;
	let data = sample::data(now);
	let Data {
		world,
		conversations,
		changes,
		harnesses,
		harness_talks,
		..
	} = match language(cx) {
		Language::English => sample::in_english(data),
		Language::Spanish => data,
	};
	let (engine, _) = Engine::start(Data::default());
	let state = cx.new(|cx| {
		let mut state = AppState::new(engine, cx);
		state.now = now;
		state.apply(Update::World(Arc::new(world)), cx);
		for (task, conversation) in conversations {
			state.apply(Update::Conversation(task, conversation), cx);
		}
		for (task, changes) in changes {
			state.apply(Update::Changes(task, changes), cx);
		}
		let review = sample::review(sample::PDF, now);
		state.apply(Update::Review(sample::PDF, Arc::new(review)), cx);
		state.apply(Update::Harnesses(Arc::new(harnesses)), cx);
		for (project, talk) in harness_talks {
			state.apply(Update::HarnessTalk(project, talk), cx);
		}
		state.screen = Screen::Task(sample::PDF);
		state
	});
	cx.new(|cx| Workspace::new(state, window, cx).only_seen())
}

impl Render for Tour {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let mut card = self.card(cx);
		let (this, painted) = (cx.entity(), cx.entity());
		let over = canvas(
			move |bounds, window, cx| {
				let space = size(
					AvailableSpace::Definite(px(CARD)),
					AvailableSpace::MinContent,
				);
				let height = card.layout_as_root(space, window, cx).height;
				let (now, x, y) = this.update(cx, |this, cx| {
					let now = this.clock.now();
					this.point(height.into(), bounds.size, now, cx);
					this.bot.step(now);
					this.go_on(now, window, cx);
					let [.., x, y] = this.glides.map(|glide| px(glide.at(now)));
					(now, x, y)
				});
				card.prepaint_at(bounds.origin + point(x, y), window, cx);
				(now, card)
			},
			move |bounds, (now, mut card), window, cx| {
				painted.read(cx).paint(now, bounds, window, cx);
				card.paint(window, cx);
				let theme = cx.theme();
				painted
					.read(cx)
					.bot
					.paint(now, bounds.origin, theme, window);
			},
		);
		div()
			.size_full()
			.relative()
			.child(
				self.behind
					.clone()
					.cached(StyleRefinement::default().absolute().size_full()),
			)
			.child(
				// Nothing behind is to be touched.
				div().absolute().inset_0().occlude().child(over.size_full()),
			)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn place(left: f32, top: f32, width: f32, height: f32) -> Bounds<Pixels> {
		Bounds::new(point(px(left), px(top)), size(px(width), px(height)))
	}

	#[test]
	fn the_first_stop_is_where_it_was_drawn() {
		let window = size(px(1440.), px(900.));
		let aim = Stop::Tasks.aim(place(8., 302., 244., 363.), None, 127., window);
		assert_eq!(aim.frame, Bounds::new(point(7., 301.), size(246., 365.)));
		assert_eq!(aim.card, point(299., 335.));
		assert_eq!((aim.bot.x, aim.bot.y), (299., 377.));
	}

	#[test]
	fn the_card_is_always_whole() {
		let (width, height, card) = (960., 600., 127.);
		for stop in Stop::ALL {
			for place in [
				place(8., 200., 244., 800.),
				place(500., 40., 456., 556.),
				place(260., 480., 300., 110.),
				place(0., 0., width, height),
			] {
				let aim = stop.aim(place, None, card, size(px(width), px(height)));
				assert!(aim.card.x >= 42. && aim.card.x + CARD <= width, "{stop:?}");
				assert!(aim.card.y >= 12. && aim.card.y + card <= height, "{stop:?}");
			}
		}
	}
}
