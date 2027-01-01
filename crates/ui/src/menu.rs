use std::rc::Rc;

use gpui::{
	AnyElement, App, Context, ElementId, Entity, FocusHandle, IntoElement, KeyDownEvent, Pixels,
	RenderOnce, Role, ScrollHandle, SharedString, Window, anchored, deferred, div, prelude::*, px,
};

use crate::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, button::focus as focus_ring, float, icon,
};

type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// A list of choices that opens from a button or from a row.
///
/// `trigger` is what is always in sight; clicking it opens the list. The arrows move, enter
/// chooses and escape closes.
#[derive(IntoElement)]
pub struct Menu {
	id: ElementId,
	name: SharedString,
	trigger: AnyElement,
	items: Vec<MenuItem>,
	side: HintSide,
	align: HintAlign,
	width: f32,
	handle: Option<MenuHandle>,
	by_keyboard: bool,
}

pub fn menu(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	trigger: impl IntoElement,
) -> Menu {
	Menu {
		id: id.into(),
		name: name.into(),
		trigger: trigger.into_any_element(),
		items: Vec::new(),
		side: HintSide::Below,
		align: HintAlign::Left,
		width: 180.,
		handle: None,
		by_keyboard: false,
	}
}

pub struct MenuItem {
	label: SharedString,
	start: Option<AnyElement>,
	note: Option<SharedString>,
	chosen: bool,
	danger: bool,
	on_click: OnClick,
}

pub fn menu_item(
	label: impl Into<SharedString>,
	on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> MenuItem {
	MenuItem {
		label: label.into(),
		start: None,
		note: None,
		chosen: false,
		danger: false,
		on_click: Rc::new(on_click),
	}
}

impl MenuItem {
	/// What goes before the words: an icon, the mark of an agent, the tile of a project.
	pub fn start(mut self, start: impl IntoElement) -> Self {
		self.start = Some(start.into_any_element());
		self
	}

	/// A few quiet words at the right, such as the key that does the same.
	pub fn note(mut self, note: impl Into<SharedString>) -> Self {
		self.note = Some(note.into());
		self
	}

	pub fn chosen(mut self, chosen: bool) -> Self {
		self.chosen = chosen;
		self
	}

	/// It deletes something.
	pub fn danger(mut self) -> Self {
		self.danger = true;
		self
	}
}

impl Menu {
	pub fn item(mut self, item: MenuItem) -> Self {
		self.items.push(item);
		self
	}

	pub fn items(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
		self.items.extend(items);
		self
	}

	/// Where the list opens. Without it, below and from the left edge.
	pub fn place(mut self, side: HintSide, align: HintAlign) -> Self {
		(self.side, self.align) = (side, align);
		self
	}

	/// For a trigger that is not a button: the keyboard reaches it and opens the list.
	pub fn by_keyboard(mut self) -> Self {
		self.by_keyboard = true;
		self
	}

	/// The least the list measures.
	pub fn width(mut self, width: f32) -> Self {
		self.width = width;
		self
	}

	/// Lets others open it too.
	pub fn handle(mut self, handle: &MenuHandle) -> Self {
		self.handle = Some(handle.clone());
		self
	}
}

/// Opens a menu from somewhere else than its trigger, such as a right click or a key.
#[derive(Clone)]
pub struct MenuHandle(Entity<Open>);

impl MenuHandle {
	/// For a menu of this view.
	pub fn new<V: 'static>(cx: &mut Context<V>) -> Self {
		let open = cx.new(|cx| Open::new(cx));
		cx.observe(&open, |_, _, cx| cx.notify()).detach();
		Self(open)
	}

	pub fn open(&self, window: &mut Window, cx: &mut App) {
		Open::open(&self.0, 0, window, cx);
	}

	pub fn is_open(&self, cx: &App) -> bool {
		self.0.read(cx).at.is_some()
	}
}

struct Open {
	/// The row the keyboard is on, while the list is open.
	at: Option<usize>,
	focus: FocusHandle,
	before: Option<FocusHandle>,
	scroll: ScrollHandle,
	/// Where what opens the list is in the window, from top to bottom.
	trigger: (Pixels, Pixels),
}

impl Open {
	fn new(cx: &mut App) -> Self {
		Self {
			at: None,
			focus: cx.focus_handle(),
			before: None,
			scroll: ScrollHandle::new(),
			trigger: Default::default(),
		}
	}

	fn open(this: &Entity<Self>, at: usize, window: &mut Window, cx: &mut App) {
		let before = window.focused(cx);
		let focus = this.update(cx, |this, cx| {
			(this.at, this.before) = (Some(at), before);
			this.scroll.scroll_to_item(at);
			cx.notify();
			this.focus.clone()
		});
		focus.focus(window, cx);
	}

	fn close(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
		let before = this.update(cx, |this, cx| {
			this.at = None;
			cx.notify();
			this.before.take()
		});
		if let Some(before) = before {
			before.focus(window, cx);
		}
	}
}

impl RenderOnce for Menu {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let open = match self.handle {
			Some(handle) => handle.0,
			None => window.use_keyed_state(self.id.clone(), cx, |_, cx| Open::new(cx)),
		};
		let (at, focus, scroll) = {
			let open = open.read(cx);
			(open.at, open.focus.clone(), open.scroll.clone())
		};
		let chosen = self.items.iter().position(|item| item.chosen).unwrap_or(0);
		let list = at.map(|at| {
			let actions: Vec<OnClick> = self
				.items
				.iter()
				.map(|item| item.on_click.clone())
				.collect();
			let marked = self.items.iter().any(|item| item.chosen);
			let count = self.items.len();
			let rows = self.items.into_iter().enumerate().map(|(ix, item)| {
				let (open, over, act) = (open.clone(), open.clone(), item.on_click);
				let ink = if item.danger {
					theme.bad_ink
				} else {
					theme.text_1
				};
				div()
					.id(ix)
					.role(Role::MenuItem)
					.aria_label(item.label.clone())
					.flex()
					.items_center()
					.gap(px(9.))
					.h(px(28.))
					.pl(px(8.))
					.pr(px(9.))
					.rounded(px(6.))
					.text_color(ink)
					.when(ix == at, |row| row.bg(theme.fill_2))
					.on_mouse_move(move |_, _, cx| {
						over.update(cx, |open, cx| {
							if open.at.is_some_and(|at| at != ix) {
								open.at = Some(ix);
								cx.notify();
							}
						});
					})
					.on_click(move |_, window, cx| {
						cx.stop_propagation();
						Open::close(&open, window, cx);
						act(window, cx);
					})
					.children(item.start)
					.child(
						div()
							.flex_1()
							.min_w_0()
							.whitespace_nowrap()
							.child(item.label),
					)
					.children(item.note.map(|note| {
						div()
							.flex_none()
							.text_size(px(12.))
							.text_color(theme.text_3)
							.child(note)
					}))
					.when(marked, |row| {
						row.child(div().flex_none().w(px(12.)).when(item.chosen, |mark| {
							mark.child(icon(IconName::Check).size(12.).color(theme.accent_ink))
						}))
					})
			});
			let (keys, out) = (open.clone(), open.clone());
			let list = float(cx)
				.id("list")
				.role(Role::Menu)
				.aria_label(self.name.clone())
				.track_focus(&focus)
				.occlude()
				.flex()
				.flex_col()
				.gap(px(1.))
				.min_w(px(self.width))
				.max_h(px(420.))
				.overflow_y_scroll()
				.track_scroll(&scroll)
				.p(px(5.))
				.rounded(px(10.))
				.sans()
				.type_size(13., 16.)
				.weight(400.)
				.text_color(theme.text_1)
				.children(rows)
				.on_mouse_down_out(move |_, window, cx| Open::close(&out, window, cx))
				.on_key_down(move |event: &KeyDownEvent, window, cx| {
					let to = match event.keystroke.key.as_str() {
						"down" => (at + 1) % count,
						"up" => (at + count - 1) % count,
						"home" => 0,
						"end" => count - 1,
						"enter" | "space" => {
							cx.stop_propagation();
							Open::close(&keys, window, cx);
							actions[at](window, cx);
							return;
						}
						"escape" | "tab" => {
							cx.stop_propagation();
							Open::close(&keys, window, cx);
							return;
						}
						_ => return,
					};
					cx.stop_propagation();
					keys.update(cx, |open, cx| {
						open.at = Some(to);
						open.scroll.scroll_to_item(to);
						cx.notify();
					});
				});
			let height = (11. + 29. * count as f32).min(420.) + 5. + 8.;
			let (top, bottom) = open.read(cx).trigger;
			let over = f32::from(top) - height;
			let under = f32::from(window.viewport_size().height - bottom) - height;
			// On the other side if it only fits there, so it never covers what opens it.
			let below = match self.side == HintSide::Below {
				true => under >= 0. || over < 0.,
				false => over < 0. && under >= 0.,
			};
			let corner = self.align;
			let anchor = match (below, corner) {
				(true, HintAlign::Left) => gpui::Anchor::TopLeft,
				(true, HintAlign::Center) => gpui::Anchor::TopCenter,
				(true, HintAlign::Right) => gpui::Anchor::TopRight,
				(false, HintAlign::Left) => gpui::Anchor::BottomLeft,
				(false, HintAlign::Center) => gpui::Anchor::BottomCenter,
				(false, HintAlign::Right) => gpui::Anchor::BottomRight,
			};
			let place = div().absolute().size_0();
			let place = if below {
				place.top_full().mt(px(5.))
			} else {
				place.top_0().mt(px(-5.))
			};
			let place = match corner {
				HintAlign::Left => place.left_0(),
				HintAlign::Center => place.left_1_2(),
				HintAlign::Right => place.right_0(),
			};
			place.child(
				deferred(
					anchored()
						.anchor(anchor)
						.snap_to_window_with_margin(px(8.))
						.child(list),
				)
				.with_priority(2),
			)
		});
		let has_items = at.is_some();
		let (keyed, placed) = (open.clone(), open.clone());
		div()
			.on_children_prepainted(move |bounds, _, cx| {
				if let Some(trigger) = bounds.first() {
					placed.update(cx, |open, _| {
						open.trigger = (trigger.top(), trigger.bottom())
					});
				}
			})
			.id(self.id)
			.relative()
			.flex_none()
			.role(Role::Button)
			.aria_label(self.name)
			.aria_expanded(has_items)
			.when(self.by_keyboard, |menu| {
				menu.tab_index(0)
					.rounded(px(6.))
					.focus_visible(|style| style.shadow(focus_ring(theme.accent)))
			})
			.child(self.trigger)
			.children(list)
			// A click with the keys is only for what has the focus, which is inside the trigger.
			.on_key_down(move |event: &KeyDownEvent, window, cx| {
				let stroke = &event.keystroke;
				if !has_items
					&& !stroke.modifiers.modified()
					&& matches!(stroke.key.as_str(), "enter" | "space" | "down")
				{
					cx.stop_propagation();
					Open::open(&keyed, chosen, window, cx);
				}
			})
			.on_click(move |_, window, cx| {
				cx.stop_propagation();
				if open.read(cx).at.is_none() {
					Open::open(&open, chosen, window, cx);
				}
			})
	}
}
