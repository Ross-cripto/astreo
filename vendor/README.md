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
| Rounded clipping: `overflow_hidden` follows the corners of its box (`ContentMask::rounded`) | `gpui/src/window.rs`, `gpui/src/style.rs`, both renderers |
| `letter_spacing` | `gpui/src/text_system*`, the text system of each platform |
| `text_balance` and `text_pretty`: line breaks for headings and paragraphs | `gpui/src/text_system/line_layout.rs` |

## What we changed

- The baseline of a line is rounded like browsers do.
- A space at the end of a line no longer pushes its word to the next one.
- macOS no longer thickens the glyphs.
- `.SystemUIFont` also works as a fallback font on macOS.

## Moving to a new version

Replace the folders with the published crates in one commit, then apply our diff again in another.
