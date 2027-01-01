use super::{controls, theme::*};
use crate::review::{
    diff::LineKind,
    model::{CodeLine, OldLine, TextSegment},
    syntax::SyntaxToken,
};
use gpui::{prelude::*, *};

const CODE_LINE_GROUP: &str = "code-line-gutter";

fn syntax_color(token: SyntaxToken) -> Rgba {
    match token {
        SyntaxToken::Code => CODE,
        SyntaxToken::Keyword => SYNTAX_KEYWORD,
        SyntaxToken::String => SYNTAX_STRING,
        SyntaxToken::Function => SYNTAX_FUNCTION,
        SyntaxToken::Type => SYNTAX_TYPE,
        SyntaxToken::Number => SYNTAX_NUMBER,
        SyntaxToken::Punctuation => SYNTAX_PUNCTUATION,
    }
}

fn number_column(number: usize) -> Div {
    div()
        .w(px(LINE_NUMBER_WIDTH))
        .flex_shrink_0()
        .pr(px(CODE_GAP))
        .text_size(px(CODE_META_SIZE))
        .text_right()
        .text_color(LINE_NUMBER)
        .child(number.to_string())
}

fn styled_line(text: &str, segments: &[TextSegment], context: bool, removed: bool) -> StyledText {
    let runs = segments
        .iter()
        .map(|segment| {
            let color = if segment.token != SyntaxToken::Code {
                syntax_color(segment.token)
            } else if removed {
                REMOVED_INK
            } else if context {
                CODE_CONTEXT
            } else {
                CODE
            };
            TextRun {
                len: segment.range.len(),
                font: controls::code_font(),
                color: color.into(),
                background_color: segment.word_highlight.then_some(ADDED_WORD.into()),
                underline: None,
                strikethrough: None,
            }
        })
        .collect();
    StyledText::new(text.to_owned()).with_runs(runs)
}

fn text_column(content: impl IntoElement, offset: Pixels) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .child(div().ml(-offset).flex_shrink_0().child(content))
}

fn line_row(gutter: impl IntoElement, kind: LineKind, text: StyledText, offset: Pixels) -> Div {
    controls::row()
        .w_full()
        .gap_0()
        .h(px(CODE_HEIGHT))
        .font(controls::code_font())
        .text_size(px(CODE_SIZE))
        .line_height(px(CODE_HEIGHT))
        .whitespace_nowrap()
        .when(kind == LineKind::Added, |element| element.bg(ADDED_LINE))
        .child(gutter)
        .child(
            div()
                .w(px(CHANGE_BAR_WIDTH))
                .h_full()
                .flex_shrink_0()
                .when(kind == LineKind::Added, |element| element.bg(ADDED))
                .when(kind == LineKind::Modified, |element| element.bg(MODIFIED)),
        )
        .child(div().w(px(CODE_GAP)).flex_shrink_0())
        .child(text_column(text, offset))
}

fn line_text(line: &CodeLine) -> StyledText {
    styled_line(
        &line.text,
        &line.segments,
        line.kind == LineKind::Context,
        false,
    )
}

pub fn code_line(line: &CodeLine, offset: Pixels) -> Div {
    line_row(
        number_column(line.number),
        line.kind,
        line_text(line),
        offset,
    )
}

pub fn old_line(line: &OldLine, offset: Pixels) -> Div {
    let text = styled_line(&line.text, &line.segments, false, line.removed);
    line_row(number_column(line.number), LineKind::Context, text, offset)
}

fn prefix_width(prefix: &str, window: &Window) -> Pixels {
    let run = TextRun {
        len: prefix.len(),
        font: controls::code_font(),
        color: CODE.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(prefix.to_owned().into(), px(CODE_SIZE), &[run], None)
        .width
}

fn ghost_row(text: &str, prefix: &str, offset: Pixels, window: &Window) -> Div {
    let runs = vec![TextRun {
        len: text.len(),
        font: controls::code_font(),
        color: GHOST_INK.into(),
        background_color: None,
        underline: None,
        strikethrough: Some(StrikethroughStyle {
            thickness: px(STRIKE_WIDTH),
            color: Some(GHOST_STRIKE.into()),
        }),
    }];
    let content = controls::row()
        .gap_0()
        .child(div().w(prefix_width(prefix, window)).flex_shrink_0())
        .child(StyledText::new(text.to_owned()).with_runs(runs));
    controls::row()
        .w_full()
        .gap_0()
        .h(px(GHOST_HEIGHT + GHOST_TOP))
        .pt(px(GHOST_TOP))
        .mb(px(GHOST_BOTTOM))
        .font(controls::code_font())
        .text_size(px(GHOST_SIZE))
        .line_height(px(GHOST_HEIGHT))
        .whitespace_nowrap()
        .child(div().w(px(CODE_INSET)).flex_shrink_0())
        .child(text_column(content, offset))
}

pub fn ghost(line: &OldLine, offset: Pixels, window: &Window) -> Div {
    let (prefix, text) = line.text.split_at(line.indent_bytes);
    ghost_row(text, prefix, offset, window)
}

pub fn fragment(line: &CodeLine, offset: Pixels, window: &Window) -> Div {
    let Some(fragment) = &line.ghost_fragment else {
        return div();
    };
    let prefix = &line.text[..fragment.start];
    ghost_row(&fragment.text, prefix, offset, window)
}

pub fn notable_line(
    line: &CodeLine,
    index: usize,
    offset: Pixels,
    entity: Entity<crate::app_state::AstreoView>,
) -> Div {
    let gutter = div()
        .id(("note-gutter", index))
        .group(CODE_LINE_GROUP)
        .relative()
        .w(px(LINE_NUMBER_WIDTH))
        .h(px(CODE_HEIGHT))
        .flex_shrink_0()
        .cursor_pointer()
        .child(number_column(line.number).group_hover(CODE_LINE_GROUP, |style| style.opacity(0.)))
        .child(
            div()
                .absolute()
                .right(px(CODE_GAP))
                .top(px((CODE_HEIGHT - BODY_LG_SIZE) / 2.))
                .opacity(0.)
                .group_hover(CODE_LINE_GROUP, |style| style.opacity(1.))
                .child(
                    controls::icon("note")
                        .size(px(BODY_LG_SIZE))
                        .text_color(LAVENDER),
                ),
        )
        .on_click(move |_, window, app| {
            entity.update(app, |view, cx| {
                view.open_composer_at_line(index, window, cx)
            })
        });
    line_row(gutter, line.kind, line_text(line), offset)
}
