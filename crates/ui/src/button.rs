use gpui::{
	App, ClickEvent, ElementId, FocusHandle, Hsla, IntoElement, RenderOnce, Role, SharedString,
	Window, div, prelude::*, px, white,
};

use crate::{ActiveTheme, HintAlign, HintSide, IconName, TextExt, hint, hint::is_shown, icon};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
	/// What moves the work forward: one per screen.
	Main,
	#[default]
	Flat,
	/// Without a background.
	Bare,
	/// It deletes something.
	Danger,
}

/// A button with words.
#[derive(IntoElement)]
pub struct Button {
	id: ElementId,
	label: SharedString,
	kind: ButtonKind,
	height: f32,
	padding: Option<f32>,
	corner: Option<f32>,
	roomy: bool,
	key: Option<SharedString>,
	icon: Option<IconName>,
	color: Option<Hsla>,
	background: Option<Hsla>,
	name: Option<SharedString>,
	enter: bool,
	disabled: bool,
	focus: Option<FocusHandle>,
	on_click: Option<OnClick>,
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
	Button {
		id: id.into(),
		label: label.into(),
		kind: ButtonKind::default(),
		height: 26.,
		padding: None,
		corner: None,
		roomy: false,
		key: None,
		icon: None,
		color: None,
		background: None,
		name: None,
		enter: false,
		disabled: false,
		focus: None,
		on_click: None,
	}
}

impl Button {
	pub fn kind(mut self, kind: ButtonKind) -> Self {
		self.kind = kind;
		self
	}

	/// 26 without it. From 40 on it is one for phones, with bigger words.
	pub fn height(mut self, height: f32) -> Self {
		self.height = height;
		self
	}

	/// The room at each side of the words, where the usual one is short.
	pub fn padding(mut self, padding: f32) -> Self {
		self.padding = Some(padding);
		self
	}

	pub fn corner(mut self, corner: f32) -> Self {
		self.corner = Some(corner);
		self
	}

	/// For what stands alone in the middle of a screen: wider, with the words of a phone.
	pub fn roomy(mut self) -> Self {
		self.roomy = true;
		self
	}

	/// The key that does the same, written after the words.
	pub fn key(mut self, key: impl Into<SharedString>) -> Self {
		self.key = Some(key.into());
		self
	}

	pub fn icon(mut self, icon: IconName) -> Self {
		self.icon = Some(icon);
		self
	}

	/// The colour of its words, when they are not those of its kind.
	pub fn color(mut self, color: Hsla) -> Self {
		self.color = Some(color);
		self
	}

	/// Its background, when it is not that of its kind.
	pub fn background(mut self, background: Hsla) -> Self {
		self.background = Some(background);
		self
	}

	/// For a button that the keyboard is brought to from elsewhere.
	pub fn focus(mut self, focus: &FocusHandle) -> Self {
		self.focus = Some(focus.clone());
		self
	}

	/// What a screen reader says, when the words alone don't tell what it is about.
	pub fn name(mut self, name: impl Into<SharedString>) -> Self {
		self.name = Some(name.into());
		self
	}

	/// Shows at its end that the Enter key does the same.
	pub fn enter(mut self) -> Self {
		self.enter = true;
		self
	}

	/// In sight, and not possible yet.
	pub fn disabled(mut self, disabled: bool) -> Self {
		self.disabled = disabled;
		self
	}

	pub fn on_click(
		mut self,
		on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
	) -> Self {
		self.on_click = Some(Box::new(on_click));
		self
	}
}

impl RenderOnce for Button {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let big = self.height >= 40.;
		let (background, color, over) = match self.kind {
			ButtonKind::Main => (theme.accent_fill, white(), theme.accent_fill.opacity(0.9)),
			ButtonKind::Flat => (theme.fill_2, theme.text_1, theme.fill_3),
			ButtonKind::Bare => (gpui::transparent_black(), theme.text_2, theme.fill_1),
			ButtonKind::Danger => (theme.bad_soft, theme.bad_ink, theme.bad_gutter),
		};
		let (background, over) = match self.background {
			Some(own) => (own, own.opacity(1.5)),
			None => (background, over),
		};
		let (background, color, over, key) = if self.disabled {
			(theme.fill_2, theme.text_3, theme.fill_2, theme.line_3)
		} else {
			(background, color, over, white().opacity(0.17))
		};
		div()
			.id(self.id)
			.role(Role::Button)
			.aria_label(self.name.unwrap_or_else(|| self.label.clone()))
			.when(!self.disabled, |button| button.tab_index(0))
			.when(self.disabled, |button| button.aria_disabled(true))
			.when_some(self.focus, |button, focus| button.track_focus(&focus))
			.flex_none()
			.flex()
			.items_center()
			.justify_center()
			.gap(px(if self.enter { 10. } else { 6. }))
			.h(px(self.height))
			.px(px(self.padding.unwrap_or(match (self.roomy, big) {
				(true, _) => 20.,
				(false, true) => 16.,
				(false, false) => 10.,
			})))
			.rounded(px(self.corner.unwrap_or(match (self.roomy, big) {
				(true, _) => 10.,
				(false, true) => 12.,
				(false, false) => 7.,
			})))
			.bg(background)
			.text_color(self.color.unwrap_or(color))
			.type_size(if big || self.roomy { 15. } else { 13. }, 16.)
			.weight(500.)
			.whitespace_nowrap()
			.hover(move |style| style.bg(over))
			.focus_visible(|style| style.shadow(focus(theme.accent)))
			.children(self.icon.map(|name| icon(name).size(13.)))
			.child(self.label)
			.children(
				// In this weight the system's keys don't come in for the ones Geist lacks.
				self.key.map(|key| {
					div()
						.font_family(".SystemUIFont")
						.text_px(11.)
						.opacity(0.8)
						.child(key)
				}),
			)
			.when(self.enter, |button| {
				button.child(
					div()
						.flex()
						.items_center()
						.justify_center()
						.w(px(22.))
						.h(px(20.))
						.mr(px(-8.))
						.rounded(px(5.))
						.bg(key)
						.child(icon(IconName::Enter).size(13.).stroke(1.5)),
				)
			})
			.when_some(
				self.on_click.filter(|_| !self.disabled),
				|button, on_click| button.on_click(on_click),
			)
	}
}

/// The ring around what the keyboard is on. It is inside the edge: one outside is painted under the
/// whole box too, and would fill a button without background.
pub fn focus(color: Hsla) -> Vec<gpui::BoxShadow> {
	vec![
		gpui::BoxShadow::new(px(0.), px(0.), color)
			.spread_radius(px(2.))
			.inset(),
	]
}

/// A button that is only an icon: its name shows while the pointer is over it.
#[derive(IntoElement)]
pub struct IconButton {
	id: ElementId,
	icon: IconName,
	name: SharedString,
	key: Option<SharedString>,
	width: f32,
	height: f32,
	icon_size: f32,
	radius: f32,
	selected: bool,
	background: Option<Hsla>,
	color: Option<Hsla>,
	side: HintSide,
	align: HintAlign,
	over: Option<Hsla>,
	note: Option<SharedString>,
	tab_stop: bool,
	count: Option<(SharedString, Hsla, SharedString)>,
	on_click: Option<OnClick>,
}

pub fn icon_button(
	id: impl Into<ElementId>,
	icon: IconName,
	name: impl Into<SharedString>,
) -> IconButton {
	IconButton {
		id: id.into(),
		icon,
		name: name.into(),
		key: None,
		width: 28.,
		height: 28.,
		icon_size: 14.,
		radius: 7.,
		selected: false,
		background: None,
		color: None,
		side: HintSide::default(),
		align: HintAlign::default(),
		over: None,
		note: None,
		tab_stop: true,
		count: None,
		on_click: None,
	}
}

impl IconButton {
	/// The side of the button and the side of its icon. Without it, 28 and 14.
	pub fn size(mut self, size: f32, icon_size: f32) -> Self {
		(self.width, self.height, self.icon_size) = (size, size, icon_size);
		self
	}

	pub fn width(mut self, width: f32) -> Self {
		self.width = width;
		self
	}

	pub fn radius(mut self, radius: f32) -> Self {
		self.radius = radius;
		self
	}

	pub fn selected(mut self, selected: bool) -> Self {
		self.selected = selected;
		self
	}

	pub fn background(mut self, background: Hsla) -> Self {
		self.background = Some(background);
		self
	}

	pub fn color(mut self, color: Hsla) -> Self {
		self.color = Some(color);
		self
	}

	pub fn key(mut self, key: impl Into<SharedString>) -> Self {
		self.key = Some(key.into());
		self
	}

	/// Where its name shows. Without it, below and centred.
	pub fn hint(mut self, side: HintSide, align: HintAlign) -> Self {
		(self.side, self.align) = (side, align);
		self
	}

	/// A few quiet words after its name.
	pub fn note(mut self, note: impl Into<SharedString>) -> Self {
		self.note = Some(note.into());
		self
	}

	/// Whether the tab key stops at it, for buttons that are not always in sight.
	pub fn tab_stop(mut self, tab_stop: bool) -> Self {
		self.tab_stop = tab_stop;
		self
	}

	/// How many things wait there, in its colour, and the same in words for who does not see it.
	pub fn count(
		mut self,
		count: impl Into<SharedString>,
		color: Hsla,
		said: impl Into<SharedString>,
	) -> Self {
		self.count = Some((count.into(), color, said.into()));
		self
	}

	/// The background while the pointer is over it.
	pub fn over(mut self, over: Hsla) -> Self {
		self.over = Some(over);
		self
	}

	pub fn on_click(
		mut self,
		on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
	) -> Self {
		self.on_click = Some(Box::new(on_click));
		self
	}
}

impl RenderOnce for IconButton {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let filled = self.background.is_some() || self.selected;
		let over = self
			.over
			.unwrap_or(if filled { theme.fill_3 } else { theme.fill_1 });
		let shown = is_shown(&self.id, cx);
		let background = match self.background {
			_ if shown => over,
			Some(background) => background,
			None if self.selected => theme.fill_3,
			None => gpui::transparent_black(),
		};
		let color = self.color.unwrap_or(if self.selected || shown {
			theme.text_1
		} else {
			theme.text_2
		});
		let strong = self.color.unwrap_or(theme.text_1);
		let said = match &self.count {
			Some((_, _, said)) => said.clone(),
			None => self.name.clone(),
		};
		let button = div()
			.id("button")
			.role(Role::Button)
			.aria_label(said)
			.tab_index(0)
			.tab_stop(self.tab_stop)
			.flex()
			.items_center()
			.justify_center()
			.w(px(self.width))
			.h(px(self.height))
			.rounded(px(self.radius))
			.bg(background)
			.text_color(color)
			.hover(move |style| style.bg(over).text_color(strong))
			.focus_visible(|style| style.shadow(focus(theme.accent)))
			.child(icon(self.icon).size(self.icon_size))
			.when_some(self.on_click, |button, on_click| button.on_click(on_click));
		let named = hint(self.id, self.name)
			.side(self.side)
			.align(self.align)
			.when_some(self.note, |named, note| named.note(note))
			.child(button);
		let named = match self.count {
			Some((count, color, _)) => named.count(count, color),
			None => named,
		};
		match self.key {
			Some(key) => named.key(key),
			None => named,
		}
	}
}
