//! A page of a browser, painted as one more piece of the window.
//!
//! The browser runs without a window of its own: [`Page`] gives its pictures and takes what the
//! person does, and [`PageView`] is where both meet. It is the same piece in the preview of a task
//! and in the browser of a bot.

mod asks;
mod downloads;
mod keys;
mod paint;
mod pointing;
mod touch;

use std::{
	path::PathBuf,
	sync::Arc,
	time::{Duration, Instant},
};

use astreo_engine::browser::{
	Answer, Area, Asks, Frame, Hands, Input, Page, Pointed, Sight, Spot, Trouble, Viewport,
};
use astreo_ui::{ActiveTheme, ButtonKind, TextExt, button};
use gpui::{
	App, Bounds, Context, Corners, Div, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
	Keystroke, PathPromptOptions, Pixels, Point, Render, RenderImage, Role, Size, Subscription,
	Task, Window, canvas, div, point, prelude::*, px, size,
};
use smallvec::smallvec;

use crate::{
	actions::{PAGE, PageBack, PageEscape, PageForward, PageReload},
	text::browser as text,
};

use asks::{AskEvent, AskView};
use pointing::{Pointing, PointingEvent};

pub(crate) use asks::address_in_two;
pub use touch::Mark;

/// A phone of those most people have, in the pixels of its pages.
const PHONE: Size<f32> = Size {
	width: 390.,
	height: 844.,
};
const PHONE_CORNER: f32 = 20.;
/// With a picture waiting this long to be painted, nobody is looking.
const UNSEEN: Duration = Duration::from_secs(1);

pub enum PageEvent {
	/// Its address, or something else that is told of it outside the page, is another.
	Moved,
	/// What the person says about something of the page.
	Said {
		pointed: Arc<Pointed>,
		address: String,
		text: String,
	},
	/// The person no longer points at the page.
	PointingEnded,
}

/// What fits in the place there is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fit {
	/// The page takes all of it.
	#[default]
	Fill,
	/// As wide and as tall as in a phone.
	Phone,
	/// The page takes all of it and is painted at this size, for one that needs more room than there
	/// is.
	Small(f32),
}

pub struct PageView {
	page: Arc<Page>,
	sight: Sight,
	/// The last download that could not be left where the person wanted.
	not_kept: Option<String>,
	fit: Fit,
	picture: Option<Picture>,
	/// The ones before, which go once another is painted in their place.
	old: Vec<Arc<RenderImage>>,
	/// Since when there is a picture that wasn't painted.
	waiting: Option<Instant>,
	in_sight: bool,
	/// Where the page was painted, in the window.
	bounds: Bounds<Pixels>,
	/// From where it was laid out to there, as it is painted in whole pixels of the screen.
	shift: Point<Pixels>,
	focus: FocusHandle,
	/// The key that is being given to the input method.
	typed: Option<Keystroke>,
	composing: Option<String>,
	held: Option<(gpui::MouseButton, usize)>,
	ask: Option<(Entity<AskView>, Subscription)>,
	pointing: Option<(Entity<Pointing>, Subscription)>,
	/// Whose page it is, when it is of a bot.
	bot: Option<Mark>,
	/// Who had it when it was last looked at.
	hands: Hands,
	/// Those of the place that it fills, which doesn't cut what it holds.
	corners: Corners<Pixels>,
	_hear: Task<()>,
	_subscriptions: [Subscription; 4],
}

struct Picture {
	image: Arc<RenderImage>,
	/// In the pixels of the page.
	size: Size<f32>,
}

impl EventEmitter<PageEvent> for PageView {}

impl Focusable for PageView {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl PageView {
	pub fn new(page: Arc<Page>, window: &mut Window, cx: &mut Context<Self>) -> Self {
		let focus = cx.focus_handle().tab_stop(true);
		let news = page.watch();
		page.show(true);
		let hear = cx.spawn_in(window, async move |view, cx| {
			while news.recv().await.is_ok() {
				let looked =
					view.update_in(cx, |view: &mut Self, window, cx| view.look(window, cx));
				if looked.is_err() {
					return;
				}
			}
		});
		let subscriptions = [
			cx.on_release_in(window, |view, window, cx| {
				view.page.show(false);
				let pictures = view.picture.take().map(|picture| picture.image);
				for image in view.old.drain(..).chain(pictures) {
					cx.drop_image(image, Some(window));
				}
			}),
			cx.on_blur(&focus, window, |view, _, cx| {
				if view.composing.take().is_some() {
					view.page.input(Input::Composing(String::new()));
					cx.notify();
				}
			}),
			cx.on_focus(&focus, window, |view, window, cx| {
				if let Some((ask, _)) = &view.ask {
					ask.update(cx, |ask, cx| ask.take_keyboard(window, cx));
				}
			}),
			cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
		];
		let mut view = Self {
			sight: page.sight(),
			not_kept: None,
			page,
			fit: Fit::default(),
			picture: None,
			old: Vec::new(),
			waiting: None,
			in_sight: true,
			bounds: Bounds::default(),
			shift: Point::default(),
			focus,
			typed: None,
			composing: None,
			held: None,
			ask: None,
			pointing: None,
			bot: None,
			hands: Hands::Person,
			corners: Corners::default(),
			_hear: hear,
			_subscriptions: subscriptions,
		};
		view.look(window, cx);
		view
	}

	pub fn page(&self) -> &Arc<Page> {
		&self.page
	}

	/// What was last told of the page.
	pub fn sight(&self) -> &Sight {
		&self.sight
	}

	pub fn fit(&self) -> Fit {
		self.fit
	}

	pub fn set_fit(&mut self, fit: Fit, cx: &mut Context<Self>) {
		self.fit = fit;
		cx.notify();
	}

	/// A page that nobody sees doesn't send pictures.
	pub fn set_in_sight(&mut self, in_sight: bool, cx: &mut Context<Self>) {
		if self.in_sight != in_sight {
			self.in_sight = in_sight;
			self.waiting = None;
			self.page.show(in_sight);
			cx.notify();
		}
	}

	/// Tells on the page what that bot touches.
	pub fn set_bot(&mut self, mark: Mark, cx: &mut Context<Self>) {
		self.bot = Some(mark);
		self.hands = self.page.hands();
		cx.notify();
	}

	pub fn set_corners(&mut self, corners: Corners<Pixels>) {
		self.corners = corners;
	}

	pub fn is_pointing(&self) -> bool {
		self.pointing.is_some()
	}

	/// Lets the person point at something of the page, whose code is in `project`.
	pub fn start_pointing(
		&mut self,
		project: PathBuf,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let pointing = cx.new(|cx| Pointing::new(self.page.clone(), project, cx));
		let subscription =
			cx.subscribe_in(
				&pointing,
				window,
				|view, _, event, window, cx| match event {
					PointingEvent::Changed => cx.notify(),
					PointingEvent::Left => view.stop_pointing(window, cx),
					PointingEvent::Said(pointed, text) => {
						cx.emit(PageEvent::Said {
							pointed: pointed.clone(),
							address: view.sight.address.clone(),
							text: text.clone(),
						});
						view.stop_pointing(window, cx);
					}
				},
			);
		self.pointing = Some((pointing, subscription));
		window.focus(&self.focus, cx);
		cx.notify();
	}

	pub fn stop_pointing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if self.pointing.take().is_some() {
			self.page.point(None);
			window.focus(&self.focus, cx);
			cx.emit(PageEvent::PointingEnded);
			cx.notify();
		}
	}

	#[cfg(feature = "sample")]
	pub(crate) fn show_pointed(
		&mut self,
		pointed: Arc<Pointed>,
		text: &str,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.start_pointing(PathBuf::new(), window, cx);
		if let Some((pointing, _)) = &self.pointing {
			pointing.update(cx, |pointing, cx| {
				pointing.choose(pointed, window, cx);
				pointing.write(text, window, cx);
			});
		}
	}

	/// How big a pixel of the page is in the window.
	fn zoom(&self) -> f32 {
		match self.fit {
			Fit::Small(zoom) => zoom,
			Fit::Fill | Fit::Phone => 1.,
		}
	}

	fn corners(&self) -> Corners<Pixels> {
		match self.fit {
			Fit::Phone => Corners::all(px(PHONE_CORNER)),
			Fit::Fill | Fit::Small(_) => self.corners,
		}
	}

	fn spot(&self, at: Point<Pixels>) -> Spot {
		let place = at - self.bounds.origin;
		let zoom = f64::from(self.zoom());
		Spot {
			x: f64::from(place.x) / zoom,
			y: f64::from(place.y) / zoom,
		}
	}

	/// Where something of the page is in the window.
	fn place(&self, area: &Area) -> Bounds<Pixels> {
		let long = |value: f64| px(value as f32 * self.zoom());
		Bounds::new(
			self.bounds.origin + point(long(area.x), long(area.y)),
			size(long(area.width), long(area.height)),
		)
	}

	/// The browser has something new.
	fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if let Some(frame) = self.page.take_frame() {
			self.take_picture(frame);
			let waiting = *self.waiting.get_or_insert_with(Instant::now);
			if waiting.elapsed() > UNSEEN {
				// The window is hidden or behind others. It goes on when it is painted again.
				self.page.show(false);
			}
			cx.notify();
		}
		if let Some(text) = self.page.take_copied() {
			cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
		}
		let hands = self.page.hands();
		if std::mem::replace(&mut self.hands, hands) != hands {
			// Behind another screen it would take the keyboard from what is in sight.
			let drawn = window.is_action_available_in(&PageEscape, &self.focus, cx);
			if hands == Hands::Person && drawn {
				window.focus(&self.focus, cx);
			}
			cx.notify();
		}
		let sight = self.page.sight();
		if sight == self.sight {
			return;
		}
		let asks = sight.asks != self.sight.asks;
		let moved = sight.address != self.sight.address
			|| sight.loading != self.sight.loading
			|| (sight.can_go_back, sight.can_go_forward, sight.trouble)
				!= (
					self.sight.can_go_back,
					self.sight.can_go_forward,
					self.sight.trouble,
				);
		let carets = sight.caret != self.sight.caret;
		self.sight = sight;
		if asks {
			self.hear_ask(window, cx);
		}
		if carets {
			window.invalidate_character_coordinates();
		}
		if moved {
			cx.emit(PageEvent::Moved);
		}
		cx.notify();
	}

	fn take_picture(&mut self, frame: Frame) {
		let scale = self.page.scale();
		let size = size(frame.width as f32 / scale, frame.height as f32 / scale);
		let Some(pixels) = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
		else {
			return;
		};
		let image = Arc::new(RenderImage::new(smallvec![image::Frame::new(pixels)]));
		let before = self.picture.replace(Picture { image, size });
		self.old.extend(before.map(|picture| picture.image));
	}

	fn hear_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let has_keyboard = self.ask.take().is_some_and(|(ask, _)| {
			let focus = ask.focus_handle(cx);
			focus.contains_focused(window, cx)
		});
		match &self.sight.asks {
			None => {
				if has_keyboard {
					window.focus(&self.focus, cx);
				}
			}
			Some(Asks::Files { several }) => {
				let several = *several;
				self.choose_files(several, cx);
			}
			Some(asks) => {
				let (asks, address) = (asks.clone(), self.sight.address.clone());
				let ask = cx.new(|cx| AskView::new(asks, address, window, cx));
				let subscription = cx.subscribe(&ask, |view, _, AskEvent(answer): &AskEvent, _| {
					view.page.answer(answer.clone());
				});
				// A page asks when it wants. Who writes somewhere else would say yes with their enter.
				if has_keyboard || self.focus.is_focused(window) {
					ask.update(cx, |ask, cx| ask.take_keyboard(window, cx));
				}
				self.ask = Some((ask, subscription));
			}
		}
	}

	fn choose_files(&self, several: bool, cx: &mut Context<Self>) {
		let chosen = cx.prompt_for_paths(PathPromptOptions {
			files: true,
			directories: false,
			multiple: several,
			prompt: None,
		});
		let page = self.page.clone();
		cx.spawn(async move |_, _| {
			let answer = match chosen.await {
				Ok(Ok(Some(files))) => Answer::Files(files),
				_ => Answer::No,
			};
			page.answer(answer);
		})
		.detach();
	}

	/// The page is told the place it has, as it was just laid out.
	fn laid_out(
		&mut self,
		place: Bounds<Pixels>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Bounds<Pixels> {
		let bounds = window.pixel_snap_bounds(place);
		let shift = bounds.origin - place.origin;
		if shift != self.shift {
			// What goes over the page was already laid out with the one before.
			cx.defer_in(window, |_, _, cx| cx.notify());
		}
		(self.bounds, self.shift) = (bounds, shift);
		let long = |value: Pixels| (f32::from(value) / self.zoom() - 0.01).ceil().max(1.) as u32;
		self.page.resize(Viewport {
			width: long(bounds.size.width),
			height: long(bounds.size.height),
			phone: self.fit == Fit::Phone,
			dark: cx.theme().is_dark,
		});
		bounds
	}

	/// What the browser can't show by itself when it breaks.
	fn trouble(&self, cx: &mut Context<Self>) -> Option<Div> {
		// A browser that ended is for whoever opened it.
		if self.sight.trouble != Some(Trouble::Crashed) {
			return None;
		}
		let theme = cx.theme();
		Some(
			div()
				.absolute()
				.inset_0()
				.occlude()
				.flex()
				.flex_col()
				.items_center()
				.justify_center()
				.gap(px(16.))
				.bg(theme.pane)
				.type_size(15., 22.)
				.weight(500.)
				.child(text::broke(cx))
				.child(
					button("reload-broken", text::reload(cx))
						.kind(ButtonKind::Main)
						.height(32.)
						.on_click(cx.listener(|view, _, _, _| view.page.reload())),
				),
		)
	}
}

impl Render for PageView {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let theme = cx.theme();
		let phone = self.fit == Fit::Phone;
		let (laid, painted) = (cx.entity(), cx.entity());
		let screen = canvas(
			move |bounds, window, cx| {
				let bounds = laid.update(cx, |view, cx| view.laid_out(bounds, window, cx));
				(
					bounds,
					window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
				)
			},
			move |_, (bounds, hitbox), window, cx| {
				paint::paint(&painted, bounds, &hitbox, window, cx);
			},
		)
		.size_full();
		let asked = self.ask.as_ref().map(|(ask, _)| {
			let place = match &self.sight.asks {
				Some(Asks::List(list)) => Some(self.place(&list.place)),
				_ => None,
			};
			ask.update(cx, |ask, _| ask.set_place(place));
			ask.clone()
		});
		let pointing = self.pointing.as_ref().map(|(pointing, _)| {
			let (bounds, zoom) = (self.bounds.size, self.zoom());
			let under = self.sight.pointed.clone();
			pointing.update(cx, |pointing, _| pointing.set_ground(bounds, zoom, under));
			pointing.clone()
		});
		let of_person = is_of_person(&self.page);
		let touched = match (&self.bot, self.sight.touched) {
			(Some(mark), Some(touch)) if !of_person => Some(touch::touch(touch, mark, self.zoom())),
			_ => None,
		};
		// The page of a bot says when it is the person's.
		let taken =
			(self.bot.is_some() && of_person).then(|| ring(2., theme.accent, self.corners()));
		let downloads = downloads::list(
			&self.page,
			&self.sight.downloads,
			self.not_kept.as_deref(),
			cx,
		);
		let trouble = self.trouble(cx);
		let page = div()
			.id("page")
			.role(Role::WebView)
			.aria_label(self.sight.address.clone())
			.relative()
			.overflow_hidden()
			.bg(theme.pane)
			.track_focus(&self.focus)
			.key_context(PAGE)
			.on_key_down(cx.listener(Self::key_down))
			.on_key_up(cx.listener(Self::key_up))
			.on_action(cx.listener(Self::escape))
			.when(of_person, |page| {
				page.on_action(cx.listener(|view, _: &PageReload, _, _| view.page.reload()))
					.on_action(cx.listener(|view, _: &PageBack, _, _| view.page.back()))
					.on_action(cx.listener(|view, _: &PageForward, _, _| view.page.forward()))
			})
			.on_any_mouse_down(cx.listener(Self::mouse_down))
			.on_scroll(cx.listener(Self::scroll))
			.child(screen)
			.child(
				div()
					.absolute()
					.left(self.shift.x)
					.top(self.shift.y)
					.size_full()
					.children(touched)
					.children(pointing),
			)
			.children(taken)
			.children(downloads)
			.children(trouble)
			.children(asked);
		if !phone {
			return div().size_full().child(page.size_full());
		}
		div()
			.size_full()
			.flex()
			.items_center()
			.justify_center()
			.p(px(16.))
			.child(
				page.w(px(PHONE.width))
					.max_w_full()
					.h(px(PHONE.height))
					.max_h_full()
					.rounded(px(PHONE_CORNER))
					.shadow(vec![
						gpui::BoxShadow::new(px(0.), px(0.), theme.line_2).spread_radius(px(1.)),
					]),
			)
	}
}

/// A line inside the edge of what it is put in.
fn ring(width: f32, color: Hsla, corners: Corners<Pixels>) -> Div {
	let mut ring = div()
		.absolute()
		.inset_0()
		.border(px(width))
		.border_color(color);
	ring.style().corner_radii = gpui::CornersRefinement {
		top_left: Some(corners.top_left.into()),
		top_right: Some(corners.top_right.into()),
		bottom_right: Some(corners.bottom_right.into()),
		bottom_left: Some(corners.bottom_left.into()),
	};
	ring
}

/// Whether what the person does gets to the page.
fn is_of_person(page: &Page) -> bool {
	page.hands() == Hands::Person
}

#[cfg(test)]
mod tests {
	use astreo_engine::sample;
	use gpui::{TestAppContext, VisualTestContext};

	use super::*;

	struct Beside {
		page: Entity<PageView>,
		chat: FocusHandle,
	}

	impl Render for Beside {
		fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
			let chat = div().h(px(40.)).track_focus(&self.chat);
			div().size_full().child(chat).child(self.page.clone())
		}
	}

	#[gpui::test]
	fn a_page_that_asks_does_not_take_the_keyboard_from_what_is_written(cx: &mut TestAppContext) {
		cx.update(crate::prepare);
		let (beside, cx) = cx.add_window_view(|window, cx| Beside {
			page: cx.new(|cx| PageView::new(sample::payment(), window, cx)),
			chat: cx.focus_handle(),
		});
		cx.update(|window, _| window.activate_window());
		let page = beside.read_with(cx, |beside, _| beside.page.clone());
		let chat = beside.read_with(cx, |beside, _| beside.chat.clone());
		let asks = |asks: Option<Asks>, cx: &mut VisualTestContext| {
			page.update_in(cx, |page, window, cx| {
				page.sight.asks = asks;
				page.hear_ask(window, cx);
				cx.notify();
			});
			cx.run_until_parked();
		};
		let focus = |to: &FocusHandle, cx: &mut VisualTestContext| {
			cx.update(|window, cx| window.focus(to, cx));
			cx.run_until_parked();
		};
		let is_on_ask = |cx: &mut VisualTestContext| {
			page.update_in(cx, |page, window, cx| {
				let (ask, _) = page.ask.as_ref().expect("it asks");
				ask.focus_handle(cx).is_focused(window)
			})
		};
		let question = || {
			Some(Asks::Confirm {
				text: "Delete it?".into(),
			})
		};
		let of_page = page.read_with(cx, |page, _| page.focus.clone());

		focus(&chat, cx);
		asks(question(), cx);
		assert!(!is_on_ask(cx));
		asks(None, cx);
		assert!(cx.update(|window, _| chat.is_focused(window)));

		// It is answered with the keyboard by who is on the page, or goes to it.
		asks(question(), cx);
		focus(&of_page, cx);
		assert!(is_on_ask(cx));
		asks(None, cx);
		focus(&of_page, cx);
		asks(question(), cx);
		assert!(is_on_ask(cx));
		asks(None, cx);
		assert!(cx.update(|window, _| of_page.is_focused(window)));
	}
}
