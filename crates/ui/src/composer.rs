use gpui::{
	AnyElement, App, Div, ElementId, Entity, IntoElement, ParentElement, RenderOnce, Role,
	SharedString, Window, div, prelude::*, px, relative,
};
use smallvec::SmallVec;

use crate::{ActiveTheme, Field, IconName, TextExt, button::focus, field_area, float, icon};

/// The box to write to an agent or a bot.
///
/// Its children go at the left of the last row: the model, the branch. What sends or dictates
/// goes at the right, with [`Composer::action`].
#[derive(IntoElement)]
pub struct Composer {
	placeholder: SharedString,
	field: Option<Entity<Field>>,
	context: Option<(f32, SharedString)>,
	children: SmallVec<[AnyElement; 2]>,
	actions: SmallVec<[AnyElement; 3]>,
}

pub fn composer(placeholder: impl Into<SharedString>) -> Composer {
	Composer {
		placeholder: placeholder.into(),
		field: None,
		context: None,
		children: SmallVec::new(),
		actions: SmallVec::new(),
	}
}

impl Composer {
	/// Where the person writes, in 14 px on lines of 20. Without it, only the placeholder shows.
	pub fn field(mut self, field: &Entity<Field>) -> Self {
		self.field = Some(field.clone());
		self
	}

	/// How much of what the agent can keep in mind is used, from 0 to 1, and how much it can.
	pub fn context(mut self, used: f32, total: impl Into<SharedString>) -> Self {
		self.context = Some((used, total.into()));
		self
	}

	pub fn action(mut self, action: impl IntoElement) -> Self {
		self.actions.push(action.into_any_element());
		self
	}
}

impl ParentElement for Composer {
	fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
		self.children.extend(elements);
	}
}

impl RenderOnce for Composer {
	fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
		let theme = cx.theme();
		let context = self.context.map(|(used, total)| {
			let label = || {
				div()
					.type_size(11., 14.)
					.text_color(theme.text_3)
					.whitespace_nowrap()
			};
			div()
				.absolute()
				.left(px(18.))
				.right(px(18.))
				.top_0()
				.h(px(1.))
				.bg(theme.line_2)
				.child(
					div()
						.absolute()
						.left_0()
						.top_0()
						.w(relative(used))
						.h(px(1.))
						.bg(theme.text_2),
				)
				.child(
					div()
						.absolute()
						.left(relative(used))
						.bottom(px(3.))
						.w_0()
						.flex()
						.justify_center()
						.child(label().flex_none().child(format!("{:.0}%", used * 100.))),
				)
				.child(label().absolute().right_0().bottom(px(3.)).child(total))
		});
		// The boxes of the mentions already leave room around their rows.
		let is_roomy = self
			.field
			.as_ref()
			.is_some_and(|field| field.read(cx).is_roomy());
		let (above, below) = if is_roomy { (12., 8.) } else { (13., 11.) };
		let writing = match self.field {
			Some(field) => field_area(&field, cx).child(field),
			None => div()
				.type_size(14., 20.)
				.text_color(theme.text_3)
				.child(self.placeholder),
		};
		div()
			.relative()
			.flex_none()
			.child(
				float(cx)
					.rounded(px(16.))
					.child(writing.pt(px(above)).pr(px(10.)).pb(px(below)).pl(px(14.)))
					.child(
						div()
							.flex()
							.items_center()
							.pr(px(10.))
							.pb(px(10.))
							// With little room it is what is on the left that is cut, and a pill
							// starts a little before the text.
							.pl(px(8.))
							.child(
								div()
									.flex_1()
									.min_w_0()
									.overflow_x_hidden()
									.flex()
									.items_center()
									.gap(px(10.))
									.pl(px(6.))
									.children(self.children),
							)
							.child(
								div()
									.flex_none()
									.pl(px(10.))
									.flex()
									.items_center()
									.gap(px(4.))
									.children(self.actions),
							),
					),
			)
			.children(context)
	}
}

/// A choice that opens a menu, such as the model.
pub fn pill(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
	mark: Option<AnyElement>,
	cx: &App,
) -> gpui::Stateful<Div> {
	let theme = cx.theme();
	let label = label.into();
	div()
		.id(id)
		.role(Role::Button)
		.aria_label(label.clone())
		.tab_index(0)
		.flex()
		.items_center()
		.gap(px(6.))
		.h(px(26.))
		.pl(px(11.))
		.pr(px(9.))
		.border_1()
		.border_color(theme.line_2)
		.rounded(px(13.))
		.text_color(theme.text_1)
		.weight(500.)
		.whitespace_nowrap()
		.hover(|style| style.bg(theme.fill_1))
		.focus_visible(|style| style.shadow(focus(theme.accent)))
		.children(mark)
		.child(label)
		.child(icon(IconName::ChevronDown).size(12.).color(theme.text_3))
}
