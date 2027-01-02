use std::{ops::Range, rc::Rc, time::Duration};

use gpui::{
	Animation, AnimationExt, AnyElement, App, Context, ElementId, Entity, FocusHandle, IntoElement,
	KeyBinding, KeyDownEvent, MouseButton, Pixels, RenderOnce, Role, ScrollHandle, SharedString,
	Window, actions, anchored, deferred, div, prelude::*, px,
};

use crate::{
	ActiveTheme, Cursor, HintAlign, HintSide, IconName, TextExt, button::focus as focus_ring,
	float, form::toggled, icon,
};

const OPENS: Duration = Duration::from_millis(120);
const MENU: &str = "Menu";

actions!(menu, [CloseMenu]);

/// Escape is a binding because the ones of what is behind would come before a listener of keys.
pub(crate) fn bind_keys(cx: &mut App) {
	cx.bind_keys([KeyBinding::new("escape", CloseMenu, Some(MENU))]);
}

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
	open_trigger: Option<AnyElement>,
	roomy: bool,
	shift: (f32, f32),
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
		open_trigger: None,
		roomy: false,
		shift: (0., 0.),
		by_keyboard: false,
	}
}

pub struct MenuItem {
	label: SharedString,
	start: Option<AnyElement>,
	note: Option<SharedString>,
	chosen: bool,
	danger: bool,
	apart: bool,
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
		apart: false,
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

	/// A line goes over it.
	pub fn apart(mut self) -> Self {
		self.apart = true;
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

	/// What is in sight while the list is open, in the place of the trigger.
	pub fn trigger_when_open(mut self, trigger: impl IntoElement) -> Self {
		self.open_trigger = Some(trigger.into_any_element());
		self
	}

	/// For the choices of a form: taller rows, and a trigger the keyboard gets to.
	pub fn roomy(mut self) -> Self {
		self.roomy = true;
		self
	}

	/// Moves the list from its place, right and down.
	pub fn shift(mut self, right: f32, down: f32) -> Self {
		self.shift = (right, down);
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
		self.0.read(cx).cursor.at().is_some()
	}
}

struct Open {
	/// It is on a row while the list is open.
	cursor: Cursor,
	focus: FocusHandle,
	before: Option<FocusHandle>,
	scroll: ScrollHandle,
	/// Where what opens the list is in the window, from top to bottom.
	trigger: (Pixels, Pixels),
	/// The press that closed it is not over, so if it ends on the trigger it does not open it again.
	pressed_out: bool,
}

impl Open {
	fn new(cx: &mut App) -> Self {
		Self {
			cursor: Cursor::around(),
			focus: cx.focus_handle(),
			before: None,
			scroll: ScrollHandle::new(),
			trigger: Default::default(),
			pressed_out: false,
		}
	}

	fn open(this: &Entity<Self>, at: usize, window: &mut Window, cx: &mut App) {
		let before = window.focused(cx);
		let focus = this.update(cx, |this, cx| {
			this.cursor.go(at);
			this.before = before;
			this.scroll.scroll_to_item(at);
			cx.notify();
			this.focus.clone()
		});
		focus.focus(window, cx);
	}

	fn close(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
		let before = this.update(cx, |this, cx| {
			this.cursor.go(None);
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
		let roomy = self.roomy;
		let open = match self.handle {
			Some(handle) => handle.0,
			None => window.use_keyed_state(self.id.clone(), cx, |_, cx| Open::new(cx)),
		};
		let count = self.items.len();
		let was_open = open.read(cx).cursor.at().is_some();
		let (at, focus, scroll) = open.update(cx, |open, _| {
			open.cursor.keep_in(0..count);
			(open.cursor.at(), open.focus.clone(), open.scroll.clone())
		});
		if was_open && at.is_none() {
			// Nothing is left to choose: the keyboard goes back to where it was.
			let open = open.clone();
			window.defer(cx, move |window, cx| Open::close(&open, window, cx));
		}
		let chosen = self.items.iter().position(|item| item.chosen).unwrap_or(0);
		let list = at.map(|at| {
			let actions: Vec<OnClick> = self
				.items
				.iter()
				.map(|item| item.on_click.clone())
				.collect();
			let marked = self.items.iter().any(|item| item.chosen);
			let lines = self.items.iter().filter(|item| item.apart).count();
			let rows = self.items.into_iter().enumerate().map(|(ix, item)| {
				let (open, over, act) = (open.clone(), open.clone(), item.on_click);
				let ink = if item.danger {
					theme.bad_ink
				} else {
					theme.text_1
				};
				let line = item
					.apart
					.then(|| div().h(px(1.)).mx(px(4.)).my(px(5.)).bg(theme.line_1));
				let row = div()
					.id(ix)
					.role(if marked {
						Role::MenuItemRadio
					} else {
						Role::MenuItem
					})
					.aria_label(item.label.clone())
					.when(marked, |row| row.aria_toggled(toggled(item.chosen)))
					.when(ix == at, |row| row.aria_active_descendant())
					.flex()
					.items_center()
					.gap(px(9.))
					.map(|row| {
						if roomy {
							row.h(px(32.)).px(px(9.)).rounded(px(7.))
						} else {
							row.h(px(28.)).pl(px(8.)).pr(px(9.)).rounded(px(6.))
						}
					})
					.text_color(ink)
					.when(ix == at, |row| row.bg(theme.fill_2))
					.on_mouse_move(move |_, _, cx| {
						over.update(cx, |open, cx| {
							if open.cursor.at().is_some_and(|at| at != ix) {
								open.cursor.go(ix);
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
							.small()
							.text_color(theme.text_3)
							.child(note)
					}))
					.when(marked, |row| {
						let (size, color) = if roomy {
							(13., theme.text_1)
						} else {
							(12., theme.accent_ink)
						};
						row.child(div().flex_none().w(px(size)).when(item.chosen, |mark| {
							mark.child(icon(IconName::Check).size(size).color(color))
						}))
					});
				div().children(line).child(row)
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
				.when(!roomy, |list| list.gap(px(1.)))
				.min_w(px(self.width))
				.max_h(px(420.))
				.overflow_y_scroll()
				.track_scroll(&scroll)
				.p(px(5.))
				.rounded(px(if roomy { 11. } else { 10. }))
				.sans()
				.type_size(13., 16.)
				.weight(400.)
				.text_color(theme.text_1)
				.children(rows)
				.on_mouse_down_out(move |_, window, cx| {
					out.update(cx, |open, _| open.pressed_out = true);
					Open::close(&out, window, cx);
				})
				.key_context(MENU)
				.on_action({
					let open = open.clone();
					move |_: &CloseMenu, window, cx| Open::close(&open, window, cx)
				})
				.on_key_down(move |event: &KeyDownEvent, window, cx| {
					let walk: fn(&mut Cursor, Range<usize>) = match event.keystroke.key.as_str() {
						"down" => Cursor::next,
						"up" => Cursor::previous,
						"home" => Cursor::first,
						"end" => Cursor::last,
						"enter" | "space" => {
							cx.stop_propagation();
							Open::close(&keys, window, cx);
							actions[at](window, cx);
							return;
						}
						"tab" => {
							cx.stop_propagation();
							Open::close(&keys, window, cx);
							return;
						}
						_ => return,
					};
					cx.stop_propagation();
					keys.update(cx, |open, cx| {
						walk(&mut open.cursor, 0..count);
						open.scroll.scroll_to_item(open.cursor.at().unwrap_or(0));
						cx.notify();
					});
				});
			let row = if roomy { 32. } else { 29. };
			let height = (11. + row * count as f32 + 11. * lines as f32).min(420.) + 5. + 8.;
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
			let (right, down) = self.shift;
			let place = if below {
				place.top_full().mt(px(5. + down))
			} else {
				place.top_0().mt(px(-5. + down))
			};
			let place = match corner {
				HintAlign::Left => place.left(px(right)),
				HintAlign::Center => place.left_1_2().ml(px(right)),
				HintAlign::Right => place.right(px(-right)),
			};
			let list = if roomy && !cx.reduce_motion() {
				list.with_animation("opens", Animation::new(OPENS), |list, at| {
					list.opacity(at).mt(px(4. * (at - 1.)))
				})
				.into_any_element()
			} else {
				list.into_any_element()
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
		let released = open.clone();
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
			.when(roomy, |trigger| {
				trigger
					.tab_index(0)
					.rounded(px(7.))
					.focus_visible(|style| style.shadow(focus_ring(theme.accent)))
			})
			.when(self.by_keyboard, |trigger| {
				trigger
					.tab_index(0)
					.rounded(px(6.))
					.focus_visible(|style| style.shadow(focus_ring(theme.accent)))
			})
			.child(match self.open_trigger {
				Some(trigger) if has_items => trigger,
				_ => self.trigger,
			})
			.children(list)
			.on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
				released.update(cx, |open, _| open.pressed_out = false);
			})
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
				let closed = open.update(cx, |open, _| std::mem::take(&mut open.pressed_out));
				if !closed && open.read(cx).cursor.at().is_none() {
					Open::open(&open, chosen, window, cx);
				}
			})
	}
}

#[cfg(test)]
mod tests {
	use std::cell::RefCell;

	use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext, point};

	use super::*;

	actions!(test, [Leave]);

	struct Behind {
		focus: FocusHandle,
		left: usize,
		rows: Vec<&'static str>,
		chosen: Option<usize>,
		taken: Rc<RefCell<Vec<&'static str>>>,
		handle: MenuHandle,
	}

	impl Render for Behind {
		fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
			let list = menu("menu", "Menu", div().size(px(40.))).handle(&self.handle);
			let rows = self.rows.iter().enumerate().map(|(ix, name)| {
				let (name, taken) = (*name, self.taken.clone());
				menu_item(name, move |_, _| taken.borrow_mut().push(name))
					.chosen(self.chosen == Some(ix))
			});
			div()
				.size_full()
				.key_context("Behind")
				.track_focus(&self.focus)
				.on_action(cx.listener(|this, _: &Leave, _, _| this.left += 1))
				.child(list.items(rows))
		}
	}

	fn open<'a>(
		rows: &[&'static str],
		cx: &'a mut TestAppContext,
	) -> (Entity<Behind>, &'a mut VisualTestContext) {
		cx.update(bind_keys);
		cx.add_window_view(|window, cx| {
			let focus = cx.focus_handle();
			focus.focus(window, cx);
			Behind {
				focus,
				left: 0,
				rows: rows.to_vec(),
				chosen: None,
				taken: Default::default(),
				handle: MenuHandle::new(cx),
			}
		})
	}

	const TRIGGER: gpui::Point<Pixels> = point(px(10.), px(10.));

	#[gpui::test]
	fn escape_closes_the_list_before_what_is_behind(cx: &mut TestAppContext) {
		cx.update(|cx| cx.bind_keys([KeyBinding::new("escape", Leave, Some("Behind"))]));
		let (view, cx) = open(&["One"], cx);
		cx.simulate_click(TRIGGER, Modifiers::default());
		cx.simulate_keystrokes("escape");
		assert_eq!(view.read_with(cx, |view, _| view.left), 0);
		cx.simulate_keystrokes("escape");
		assert_eq!(view.read_with(cx, |view, _| view.left), 1);
	}

	#[gpui::test]
	fn a_list_without_rows_gives_the_keyboard_back(cx: &mut TestAppContext) {
		let (view, cx) = open(&[], cx);
		let is_behind = |cx: &mut VisualTestContext| {
			cx.run_until_parked();
			view.update_in(cx, |view, window, cx| {
				view.focus.is_focused(window) && !view.handle.is_open(cx)
			})
		};
		cx.simulate_click(TRIGGER, Modifiers::default());
		assert!(is_behind(cx));
		view.update_in(cx, |view, window, cx| view.handle.clone().open(window, cx));
		assert!(is_behind(cx));

		let show = |rows: &[&'static str], cx: &mut VisualTestContext| {
			view.update(cx, |view, cx| {
				view.rows = rows.to_vec();
				cx.notify();
			});
			cx.run_until_parked();
		};
		show(&["One", "Two", "Three"], cx);
		cx.simulate_click(TRIGGER, Modifiers::default());
		cx.simulate_keystrokes("end");
		show(&["One", "Two"], cx);
		cx.simulate_keystrokes("enter");
		let taken = view.read_with(cx, |view, _| view.taken.clone());
		assert_eq!(*taken.borrow(), ["Two"]);
		cx.simulate_click(TRIGGER, Modifiers::default());
		show(&[], cx);
		assert!(is_behind(cx));
	}

	#[gpui::test]
	fn a_screen_reader_follows_the_row_and_knows_the_chosen_one(cx: &mut TestAppContext) {
		let (view, cx) = open(&["One", "Two"], cx);
		view.update(cx, |view, _| view.chosen = Some(1));
		cx.simulate_accessibility_activation();
		cx.simulate_click(TRIGGER, Modifiers::default());
		cx.simulate_keystrokes("up");
		let tree = cx.update(|window, _| window.debug_a11y_tree_json());
		let tree = tree.expect("there is a tree");
		assert!(tree.contains(r#""active_descendant_focus": ""#), "{tree}");
		for told in [
			"MenuItemRadio",
			r#""toggled": "True""#,
			r#""toggled": "False""#,
		] {
			assert!(tree.contains(told), "{told} isn't in {tree}");
		}
	}
}
