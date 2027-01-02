# Our copy of GPUI

[GPUI](https://github.com/zed-industries/gpui) is the toolkit Astreo paints with. It is made by Zed
Industries and licensed under Apache-2.0; each folder keeps its `LICENSE-APACHE`.

These three crates are version 0.3.0 as published on crates.io, without their examples. The commit
that added them holds the original files, so everything we changed is one diff away:

```sh
git diff $(git log --reverse --format=%h -- vendor/gpui | head -1) -- vendor
```

## What we added

The screens of Astreo use things GPUI can't paint. Each one is measured against a browser showing
the same design.

| What | Where |
|---|---|
| `Window::paint_glass`: blurs and saturates what is behind, with rounded corners, a rounded hole and a gradient mask | `gpui/src/scene.rs`, `gpui/src/window.rs`, both renderers |
| Gradients of up to four colours, with the angle and the blending of CSS (`linear_gradient_stops`) | `gpui/src/color.rs`, both renderers |
| `Window::with_sheen`: a band of light that crosses text, which the window can move without rendering a view again (`MovingSheen`) | `gpui/src/scene.rs`, `gpui/src/window.rs`, both renderers |
| `Window::paint_film`: a picture that moves from frame to frame without rendering a view again, and stops while the window is not in front (`Film`) | `gpui/src/scene.rs`, `gpui/src/window.rs` |
| Rounded clipping: `overflow_hidden` follows the corners of its box (`ContentMask::rounded`) | `gpui/src/window.rs`, `gpui/src/style.rs`, both renderers |
| `Window::paint_image_unsnapped`: an image at a fraction of a pixel, as browsers do with one that covers its box | `gpui/src/window.rs` |
| `Window::focused_bounds`: where what has the keyboard is, to scroll to it | `gpui/src/window.rs`, `gpui/src/elements/div.rs` |
| `aria_disabled`: tells a screen reader that something in sight can't be used yet | `gpui/src/elements/div.rs` |
| `aria_modal`: tells a screen reader that what is behind can't be used meanwhile | `gpui/src/elements/div.rs` |
| `letter_spacing` | `gpui/src/text_system*`, the text system of each platform |
| `text_balance` and `text_pretty`: line breaks for headings and paragraphs | `gpui/src/text_system/line_layout.rs` |

## What we changed

- The baseline of a line is rounded like browsers do, in pixels of the screen.
- Boxes are painted on whole pixels of the screen, but text keeps the fraction where layout put it, also through lists, cached views and elements placed by hand (`prepaint_as_root`) (`LostBySnapping` in `gpui/src/taffy.rs`). Before, text in the middle or at the end of a row was off by up to a pixel.
- A space at the end of a line no longer pushes its word to the next one.
- Letters of another color in the middle of a word keep the kerning of the word, as in browsers.
- macOS no longer thickens the glyphs.
- Letters that differ only in colour are kerned with each other when no ligature can come of it, as in `src/` and `main.rs`.
- A shadow that is bigger than its box has bigger corners too, so a ring follows a round box.
- A picture that fills the width of its box gets its height from it.
- Quitting waits for what has to end for up to 3 seconds, not 0.2.
- Files dragged over the window count as the mouse, so what they are over shows it also after a key was pressed.
- `.SystemUIFont` also works as a fallback font on macOS, in every weight.
- Gradients take up to four stops, sheets of glass blur what is behind them, letters can be spaced, a light can cross a text, and round corners clip what is inside. Both renderers have all of it.
- A view that is not rendered again keeps telling a screen reader what it told in the last frame (`A11y::reuse`). Before, everything in it was gone for the reader until something in it changed.
- Any text on the screen is told to a screen reader (`Window::tell_text`), unless the button or the field it is in says it already. Before, only what had an id and a role was.
- On Linux, glyphs sit at their exact position on screens of 2x, and by default text has no hinting, no added contrast and gray edges, as on macOS.

## Moving to a new version

Replace the folders with the published crates in one commit, then apply our diff again in another.
