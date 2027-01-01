use gpui::{App, ElementId, Role, SharedString, div, prelude::*, px};

use crate::{
	ActiveTheme, HintAlign, HintSide, IconName, Menu, button::focus, icon, menu,
};

/// A choice among some that only show once it opens. What is chosen is always in sight.
///
/// The choices are the items of the [`Menu`] it gives.
pub fn select(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	chosen: impl Into<SharedString>,
	cx: &App,
) -> Menu {
	let theme = cx.theme();
	let (name, chosen) = (name.into(), chosen.into());
	let button = div()
		.id("select")
		.role(Role::ComboBox)
		.aria_label(name.clone())
		.aria_value(chosen.clone())
		.tab_index(0)
		.flex()
		.items_center()
		.gap(px(7.))
		.h(px(26.))
		.pl(px(10.))
		.pr(px(8.))
		.rounded(px(7.))
		.bg(theme.fill_2)
		.whitespace_nowrap()
		.hover(|style| style.bg(theme.fill_3))
		.focus_visible(|style| style.shadow(focus(theme.accent)))
		.child(div().min_w_0().truncate().child(chosen))
		.child(icon(IconName::ChevronDown).size(12.).color(theme.text_3));
	menu(id, name, button).place(HintSide::Below, HintAlign::Right)
}
