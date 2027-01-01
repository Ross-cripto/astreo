use gpui::Rgba;

const fn color(red: u8, green: u8, blue: u8, alpha: f32) -> Rgba {
    Rgba {
        r: red as f32 / 255.,
        g: green as f32 / 255.,
        b: blue as f32 / 255.,
        a: alpha,
    }
}

pub const LAVENDER: Rgba = color(165, 148, 255, 1.0);
pub const LAVENDER_DEEP: Rgba = color(106, 90, 230, 1.0);
pub const ON_LAVENDER: Rgba = color(255, 255, 255, 1.0);
pub const NOTE_FILL: Rgba = color(165, 148, 255, 0.1);
pub const NOTE_FILL_HOVER: Rgba = color(165, 148, 255, 0.14);
pub const NOTE_FILL_PRESSED: Rgba = color(165, 148, 255, 0.18);
pub const NOTE_EDGE: Rgba = color(165, 148, 255, 0.24);
pub const NOTE_INK: Rgba = color(236, 235, 255, 1.0);
pub const WINDOW: Rgba = color(13, 13, 13, 0.82);
pub const PANE: Rgba = color(20, 20, 20, 0.86);
pub const POPOVER_GLASS: Rgba = color(34, 34, 36, 0.86);
pub const FLOAT_GLASS: Rgba = color(40, 40, 42, 0.9);
pub const POPOVER: Rgba = color(34, 34, 36, 0.97);
pub const FLOAT: Rgba = color(40, 40, 42, 0.96);
pub const NODE: Rgba = color(34, 34, 34, 0.95);
pub const NODE_SELECTED: Rgba = color(52, 52, 52, 0.98);
pub const WELL: Rgba = color(11, 11, 14, 1.0);
pub const FILL_SUBTLE: Rgba = color(235, 235, 235, 0.06);
pub const FILL: Rgba = color(235, 235, 235, 0.08);
pub const FILL_STRONG: Rgba = color(235, 235, 235, 0.12);
pub const HAIRLINE: Rgba = color(255, 255, 255, 0.08);
pub const WINDOW_EDGE: Rgba = color(255, 255, 255, 0.13);
pub const INK_BRIGHT: Rgba = color(245, 245, 245, 1.0);
pub const INK_DIM: Rgba = color(117, 121, 129, 1.0);
pub const INK: Rgba = color(235, 235, 235, 1.0);
pub const INK_ROW: Rgba = color(207, 207, 207, 1.0);
pub const MUTED: Rgba = color(150, 150, 150, 1.0);
pub const FAINT: Rgba = color(110, 110, 110, 1.0);
pub const LINE_NUMBER: Rgba = color(87, 87, 87, 1.0);
pub const CODE: Rgba = color(214, 214, 214, 1.0);
pub const CODE_CONTEXT: Rgba = color(125, 125, 125, 1.0);
pub const ADDED: Rgba = color(16, 185, 129, 1.0);
pub const ADDED_INK: Rgba = color(110, 231, 183, 1.0);
pub const ADDED_LINE: Rgba = color(16, 185, 129, 0.07);
pub const ADDED_WORD: Rgba = color(16, 185, 129, 0.14);
pub const REMOVED_INK: Rgba = color(253, 164, 175, 1.0);
pub const GHOST_INK: Rgba = color(253, 164, 175, 0.74);
pub const GHOST_STRIKE: Rgba = color(244, 63, 94, 0.7);
pub const MODIFIED: Rgba = color(245, 180, 83, 1.0);
pub const MODIFIED_FILL: Rgba = color(245, 180, 83, 0.12);
pub const SYNTAX_KEYWORD: Rgba = color(196, 161, 255, 1.0);
pub const SYNTAX_STRING: Rgba = color(242, 180, 130, 1.0);
pub const SYNTAX_FUNCTION: Rgba = color(138, 180, 255, 1.0);
pub const SYNTAX_TYPE: Rgba = color(127, 216, 196, 1.0);
pub const SYNTAX_NUMBER: Rgba = color(247, 160, 122, 1.0);
pub const SYNTAX_PUNCTUATION: Rgba = color(169, 169, 169, 1.0);
pub const AGENT_CLAUDE: Rgba = color(217, 119, 87, 1.0);
pub const AGENT_CODEX: Rgba = color(232, 233, 237, 1.0);
pub const LOGO_INK: Rgba = color(244, 243, 248, 1.0);
pub const ICON_TOP: Rgba = color(32, 31, 41, 1.0);
pub const ICON_BOTTOM: Rgba = color(10, 10, 14, 1.0);
pub const RADIUS_XS: f32 = 4.0;
pub const RADIUS_SM: f32 = 5.0;
pub const RADIUS_MD: f32 = 6.0;
pub const RADIUS_ROW: f32 = 7.0;
pub const RADIUS_CONTROL: f32 = 8.0;
pub const RADIUS_PILL: f32 = 9.0;
pub const RADIUS_PANEL: f32 = 10.0;
pub const RADIUS_FLOAT: f32 = 11.0;
pub const RADIUS_WINDOW: f32 = 12.0;
pub const RADIUS_CARD: f32 = 14.0;
pub const RADIUS_HERO: f32 = 16.0;
pub const SPACE_XXS: f32 = 2.0;
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 6.0;
pub const SPACE_MD: f32 = 8.0;
pub const SPACE_BASE: f32 = 10.0;
pub const SPACE_LG: f32 = 12.0;
pub const SPACE_XL: f32 = 16.0;
pub const SPACE_2XL: f32 = 20.0;
pub const SPACE_3XL: f32 = 24.0;
pub const SPACE_4XL: f32 = 32.0;

pub const DISABLED_OPACITY: f32 = 0.4;
pub const FONT_UI: &str = ".SystemUIFont";
pub const FONT_CODE: &str = "JetBrains Mono";
pub const DISPLAY_SIZE: f32 = 32.;
pub const TITLE_LG_SIZE: f32 = 19.;
pub const TITLE_SIZE: f32 = 17.;
pub const HEADING_SIZE: f32 = 15.;
pub const BODY_LG_SIZE: f32 = 14.;
pub const BODY_SIZE: f32 = 13.;
pub const LABEL_SIZE: f32 = 12.5;
pub const CAPTION_SIZE: f32 = 12.;
pub const MICRO_SIZE: f32 = 11.;
pub const KBD_SIZE: f32 = 10.5;
pub const CODE_SIZE: f32 = 13.;
pub const CODE_FOCUS_SIZE: f32 = 14.;
pub const CODE_FOCUS_HEIGHT: f32 = 25.;
pub const CODE_META_SIZE: f32 = 12.;
pub const GHOST_SIZE: f32 = 11.5;
pub const GHOST_HEIGHT: f32 = 14.;
pub const GHOST_TOP: f32 = 4.;
pub const GHOST_BOTTOM: f32 = -2.;
pub const TITLEBAR_HEIGHT: f32 = 44.;
pub const TRAFFIC_LIGHT_INSET: f32 = 16.;
pub const TRAFFIC_LIGHT_CLEARANCE: f32 = 92.;
pub const SIDEBAR_WIDTH: f32 = 256.;
pub const PANEL_HEADER_HEIGHT: f32 = 52.;
pub const CODE_HEIGHT: f32 = 22.;
pub const SECTION_HEIGHT: f32 = 34.;
pub const FILE_ROW_HEIGHT: f32 = 28.;
pub const SECTION_ROW_HEIGHT: f32 = 26.;
pub const LINE_NUMBER_WIDTH: f32 = 46.;
pub const CHANGE_BAR_WIDTH: f32 = 2.;
pub const CODE_GAP: f32 = 10.;
pub const CODE_INSET: f32 = LINE_NUMBER_WIDTH + CHANGE_BAR_WIDTH + CODE_GAP;
pub const ICON_SIZE: f32 = 16.;
pub const ICON_SMALL: f32 = 13.;
pub const ICON_TILE: f32 = 18.;
pub const DOT_SIZE: f32 = 6.;
pub const BUTTON_HEIGHT: f32 = 32.;
pub const BUTTON_LARGE_HEIGHT: f32 = 34.;
pub const KBD_HEIGHT: f32 = 18.;
pub const HAIRLINE_WIDTH: f32 = 0.5;
pub const PILL_BOTTOM: f32 = 18.;
pub const FOOTER_HEIGHT: f32 = 72.;
pub const EMPTY_GLYPH_SIZE: f32 = 84.;
pub const EMPTY_TEXT_WIDTH: f32 = 440.;
pub const EMPTY_GAP: f32 = 22.;
pub const EMPTY_ROW_HEIGHT: f32 = 36.;
pub const HOME_MARGIN: f32 = 160.;
pub const HOME_TOP: f32 = 56.;
pub const HERO_HEIGHT: f32 = 290.;
pub const HERO_WELL_WIDTH: f32 = 600.;
pub const CARD_WELL_HEIGHT: f32 = 116.;
pub const CARD_GAP: f32 = 14.;
pub const WINDOW_WIDTH: f32 = 1440.;
pub const WINDOW_HEIGHT: f32 = 900.;
pub const MIN_WINDOW_WIDTH: f32 = 1024.;
pub const MIN_WINDOW_HEIGHT: f32 = 640.;
pub const PROGRESS_HEIGHT: f32 = 4.;
pub const PROGRESS_GAP: f32 = 3.;
pub const KBD_FILL: Rgba = color(235, 235, 235, 0.07);

pub const GUIDE: Rgba = Rgba {
    r: 1.,
    g: 1.,
    b: 1.,
    a: 0.10,
};
pub const STRIKE_WIDTH: f32 = 1.;

pub const SECTION_DOT_LEFT: f32 = LINE_NUMBER_WIDTH - SPACE_XL;
pub const SECTION_DOT_TOP: f32 = (SECTION_HEIGHT - DOT_SIZE) / 2.;

const fn mix(start: Rgba, end: Rgba, amount: f32) -> Rgba {
    Rgba {
        r: start.r + (end.r - start.r) * amount,
        g: start.g + (end.g - start.g) * amount,
        b: start.b + (end.b - start.b) * amount,
        a: start.a + (end.a - start.a) * amount,
    }
}

pub const PRIMARY_HOVER: Rgba = mix(LAVENDER_DEEP, LAVENDER, 0.14);
pub const PRIMARY_ACTIVE: Rgba = mix(LAVENDER_DEEP, LAVENDER, 0.26);
pub const PRIMARY_KBD_FILL: Rgba = color(255, 255, 255, 0.16);
pub const FILL_PRESSED: Rgba = color(235, 235, 235, 0.16);
pub const SEGMENT_BORDER: Rgba = color(255, 255, 255, 0.06);
pub const PRIMARY_PADDING_LEFT: f32 = 14.;
pub const PRIMARY_LARGE_PADDING_LEFT: f32 = 16.;
pub const PRIMARY_PADDING_RIGHT: f32 = 7.;
pub const SECONDARY_PADDING_LEFT: f32 = 11.;
pub const SECONDARY_PADDING_RIGHT: f32 = 6.;
pub const SECONDARY_BUTTON_HEIGHT: f32 = 28.;
pub const EMPTY_FOLDER_SIZE: f32 = 48.;
pub const DISPLAY_LINE_HEIGHT: f32 = 1.15;
pub const BODY_LINE_HEIGHT: f32 = 1.5;
pub const HERO_WELL_MAX_WIDTH: f32 = 0.55;
pub const MAX_PROGRESS_SEGMENTS: usize = 24;
pub const HOME_GRID_COLUMNS: u16 = 4;
pub const KBD_SHADOW: gpui::BoxShadow = shadow(1., 0., 0.35);
pub const PRIMARY_SHADOW: gpui::BoxShadow = shadow(1., 2., 0.4);
pub const SEGMENT_SHADOW: gpui::BoxShadow = shadow(1., 0., 0.25);

const fn shadow(offset_y: f32, blur_radius: f32, opacity: f32) -> gpui::BoxShadow {
    gpui::BoxShadow {
        color: gpui::Hsla {
            h: 0.,
            s: 0.,
            l: 0.,
            a: opacity,
        },
        offset: gpui::point(gpui::px(0.), gpui::px(offset_y)),
        blur_radius: gpui::px(blur_radius),
        spread_radius: gpui::px(0.),
    }
}

pub const TRANSPARENT: Rgba = color(0, 0, 0, 0.);

pub const LIVE_PILL_HEIGHT: f32 = 36.;
pub const LIVE_BUTTON_HEIGHT: f32 = 26.;
pub const LIVE_PULSE_MS: u64 = 1600;
pub const PILL_ENTER_MS: u64 = 160;
pub const PILL_EXIT_MS: u64 = 120;
pub const PILL_RISE: f32 = 4.;
pub const LIVE_RING_WIDTH: f32 = 1.;
pub const LIVE_RING_GROWTH: f32 = 7.;
pub const STATUS_ICON_SIZE: f32 = 12.;
// Allows the longest kbd tag plus padding and an independent live-dot slot without font access.
pub const STATUS_COLUMN_WIDTH: f32 = 96.;
pub const SINCE_TOGGLE_MIN_WIDTH: f32 = 132.;
pub const TAG_PADDING_Y: f32 = 1.;
pub const TAG_PADDING_X: f32 = 5.;
pub const SEGMENT_MIN_WIDTH: f32 = 4.;

pub const LIVE_PILL_HOVER: Rgba = mix(FLOAT_GLASS, INK, 0.025);
pub const LIVE_PILL_ACTIVE: Rgba = mix(FLOAT_GLASS, INK, 0.05);

pub const LIVE_PILL_HOVER_OPAQUE: Rgba = mix(
    color(40, 40, 42, 245. / 255.),
    color(235, 235, 235, 245. / 255.),
    0.025,
);
pub const LIVE_PILL_ACTIVE_OPAQUE: Rgba = mix(
    color(40, 40, 42, 245. / 255.),
    color(235, 235, 235, 245. / 255.),
    0.05,
);

pub const NOTE_NOTCH_FILL: Rgba = color(34, 33, 44, 1.);
pub const NOTE_FOOTER: Rgba = color(222, 216, 255, 0.5);
pub const NOTE_AVATAR_TOP: Rgba = color(185, 173, 255, 1.);
pub const NOTE_AVATAR_BOTTOM: Rgba = color(143, 124, 246, 1.);
pub const NOTE_EDITOR_EDGE: Rgba = color(165, 148, 255, 0.55);
pub const NOTE_SELECTION: Rgba = color(165, 148, 255, 0.35);
pub const NOTE_FOCUS: Rgba = color(165, 148, 255, 0.60);
pub const CODE_PEEK_INK: Rgba = color(140, 140, 140, 1.);
pub const CODE_PEEK_FILL: Rgba = color(0, 0, 0, 0.28);
pub const NOTE_MAX_WIDTH: f32 = 600.;
pub const NOTE_MARGIN_LEFT: f32 = 58.;
pub const NOTE_MARGIN_BOTTOM: f32 = 14.;
pub const NOTE_BODY_INDENT: f32 = 40.;
pub const NOTE_LINE_HEIGHT: f32 = BODY_SIZE * 1.55;
pub const NOTE_CARET_WIDTH: f32 = 1.5;
pub const NOTE_BORDER_WIDTH: f32 = 1.;
pub const NOTE_FOCUS_WIDTH: f32 = 2.;
pub const NOTE_FOCUS_GAP: f32 = 2.;
pub const NOTE_NOTCH_SIZE: f32 = 9.;
pub const NOTE_NOTCH_LEFT: f32 = 18.;
pub const NOTE_NOTCH_TOP: f32 = -5.;
pub const NOTE_META_SIZE: f32 = 11.5;
pub const CODE_PEEK_HEIGHT: f32 = 18.;
pub const NOTES_PAGE_MAX_WIDTH: f32 = 760.;
pub const NOTES_PAGE_TOP: f32 = 64.;
pub const NOTES_EMPTY_WIDTH: f32 = 420.;
pub const NOTES_MENU_WIDTH: f32 = 200.;
pub const NOTES_PAGE_CARD_PADDING_TOP: f32 = 11.;
pub const NOTES_PAGE_CARD_PADDING_BOTTOM: f32 = 12.;
pub const NOTES_PAGE_CARD_PADDING_X: f32 = 14.;
pub const NOTES_COPY_FEEDBACK_SECONDS: u64 = 2;
pub const NOTE_STRIP_FILL: Rgba = color(235, 235, 235, 0.04);
pub const MENU_HIGHLIGHT: Rgba = color(235, 235, 235, 0.09);
pub const MENU_SHADOW: gpui::BoxShadow = shadow(18., 44., 0.55);
pub const NOTE_EDITOR_GLOW: Rgba = color(165, 148, 255, 0.10);
pub const NOTE_EDITOR_GLOW_WIDTH: f32 = 3.;
pub const EMPTY_NOTES_GLYPH: f32 = 32.;
pub const EMPTY_NOTES_GAP: f32 = 14.;
pub const NOTE_STRIP_HEIGHT: f32 = 32.;
pub const NOTE_PAGE_STRIP_HEIGHT: f32 = 36.;
pub const NOTE_STRIP_MARGIN_TOP: f32 = 6.;
pub const NOTE_STRIP_MARGIN_BOTTOM: f32 = 12.;
pub const NOTE_FILE_MARGIN_TOP: f32 = 14.;
pub const NOTE_FILE_MARGIN_SIDE: f32 = 20.;
pub const NOTE_FILE_MARGIN_BOTTOM: f32 = 10.;
pub const NOTE_COMPOSER_FOOTER_BOTTOM: f32 = 10.;
pub const NOTE_COMPOSER_FOOTER_RIGHT: f32 = 10.;
pub const NOTES_MENU_PADDING: f32 = 5.;
pub const NOTES_MENU_ITEM_PADDING_X: f32 = 10.;
pub const NOTES_PAGE_HEADING_TOP: f32 = 36.;
pub const NOTES_PAGE_RESOLVED_HEADING_TOP: f32 = 28.;
pub const NOTES_PAGE_PADDING_X: f32 = 32.;
pub const NOTE_AVATAR_ANGLE: f32 = 160.;

pub const MENU_DETAIL: Rgba = color(122, 122, 122, 1.);
pub const MENU_CAPTION: Rgba = color(138, 138, 138, 1.);
pub const MENU_DIM: Rgba = color(189, 189, 189, 1.);
pub const MENU_GAP: f32 = 4.;
pub const ALSO_IN_CHIP_HEIGHT: f32 = 24.;
pub const SEARCH_TEXT_SIZE: f32 = 13.5;
pub const COMPARE_MENU_WIDTH: f32 = 468.;
pub const WORKTREE_MENU_WIDTH: f32 = 420.;
pub const MENU_SEARCH_HEIGHT: f32 = 46.;
pub const MENU_ROW_HEIGHT: f32 = 32.;
pub const MENU_DOUBLE_ROW_HEIGHT: f32 = 50.;
pub const MENU_GROUP_HEIGHT: f32 = 26.;
pub const MENU_FOOTER_HEIGHT: f32 = 38.;
pub const MENU_WINDOW_CLEARANCE: f32 = 140.;
pub const MENU_SPINNER_SIZE: f32 = 11.;
pub const MENU_SPINNER_MS: u64 = 800;
pub const PLATE_BRANCH_MAX_WIDTH: f32 = 240.;
pub const PLATE_COMPARE_MAX_WIDTH: f32 = 320.;
pub const ALSO_IN_CHIP_MAX_WIDTH: f32 = 260.;
pub const PLATE_HEIGHT: f32 = 28.;
pub const PLATE_CLOSE_SIZE: f32 = 18.;
pub const PLATE_CLOSE_ICON_SIZE: f32 = 9.;
pub const MENU_EMPTY_PADDING_TOP: f32 = 26.;
pub const MENU_EMPTY_PADDING_BOTTOM: f32 = 28.;
