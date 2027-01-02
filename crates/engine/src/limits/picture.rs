//! The picture of a guardrail as an agent hands it in. It is data of others: only what its program
//! has written in it is drawn, so the picture says what the rule checks and a new rule brings a new
//! one.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Show, Swatch, proposal::is_hidden};

const MOST_COLORS: usize = 12;
const MOST_SIZES: usize = 8;
const SIZES: std::ops::RangeInclusive<u16> = 6..=200;
const WIDTHS: std::ops::RangeInclusive<u16> = 240..=4096;
const LONGEST_FONT: usize = 40;
const LONGEST_COLOR_NAME: usize = 24;
const LONGEST_LABEL: usize = 24;
const LONGEST_TITLE: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum NewShow {
	Colors(Vec<NewSwatch>),
	Letter { font: String, sizes: Vec<u16> },
	Width { pixels: u16, title: String },
	Keyboard { field: String, button: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSwatch {
	pub name: String,
	/// As `#rrggbb`.
	pub color: String,
}

impl NewShow {
	/// What the window draws, or why it can't be drawn for a program with this code.
	pub(super) fn check(&self, code: &str) -> Result<Show, String> {
		let lower = code.to_lowercase();
		let number = |number: u16| {
			let number = number.to_string();
			let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
			code.match_indices(&number).any(|(at, _)| {
				!digit(code[..at].chars().next_back())
					&& !digit(code[at + number.len()..].chars().next())
			})
		};
		let unwritten = |what: &str| {
			format!("the script has to have {what} written in it, as the picture says")
		};
		match self {
			Self::Colors(swatches) => {
				if swatches.is_empty() || swatches.len() > MOST_COLORS {
					return Err(format!("from 1 to {MOST_COLORS} colors"));
				}
				let swatch = |swatch: &NewSwatch| {
					let hex = swatch.color.strip_prefix('#').unwrap_or_default();
					let good = hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
					let color = good.then(|| u32::from_str_radix(hex, 16).ok()).flatten();
					let color = color.ok_or("each color as `#rrggbb`")?;
					let hex = hex.to_ascii_lowercase();
					if !lower.contains(&format!("#{hex}")) && !lower.contains(&format!("0x{hex}")) {
						return Err(unwritten(&format!("#{hex}")));
					}
					let name = cut(&swatch.name, LONGEST_COLOR_NAME)?;
					Ok(Swatch { name, color })
				};
				let swatches = swatches.iter().map(swatch);
				Ok(Show::Colors(swatches.collect::<Result<_, _>>()?))
			}
			Self::Letter { font, sizes } => {
				let font = font.trim();
				let plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
				if font.is_empty()
					|| font.chars().count() > LONGEST_FONT
					|| !font.chars().all(plain)
				{
					return Err("the font by its name only".into());
				}
				if !lower.contains(&font.to_lowercase()) {
					return Err(unwritten(font));
				}
				let mut sizes = sizes.clone();
				sizes.sort_unstable();
				sizes.dedup();
				if sizes.is_empty()
					|| sizes.len() > MOST_SIZES
					|| !sizes.iter().all(|size| SIZES.contains(size))
				{
					return Err(format!(
						"from 1 to {MOST_SIZES} sizes, each from {} to {}",
						SIZES.start(),
						SIZES.end()
					));
				}
				if let Some(size) = sizes.iter().find(|size| !number(**size)) {
					return Err(unwritten(&size.to_string()));
				}
				Ok(Show::Letter {
					font: font.into(),
					sizes,
				})
			}
			Self::Width { pixels, title } => {
				if !WIDTHS.contains(pixels) {
					return Err(format!(
						"a width from {} to {} pixels",
						WIDTHS.start(),
						WIDTHS.end()
					));
				}
				if !number(*pixels) {
					return Err(unwritten(&pixels.to_string()));
				}
				Ok(Show::Width {
					pixels: *pixels,
					title: cut(title, LONGEST_TITLE)?,
				})
			}
			Self::Keyboard { field, button } => {
				if !code.contains("Tab") {
					return Err(unwritten("Tab"));
				}
				Ok(Show::Keyboard {
					field: cut(field, LONGEST_LABEL)?,
					button: cut(button, LONGEST_LABEL)?,
				})
			}
		}
	}
}

/// One line of at most `longest` letters, without what can't be seen.
fn cut(text: &str, longest: usize) -> Result<String, String> {
	let seen: String = text
		.chars()
		.filter(|c| !is_hidden(*c) && *c != '\t')
		.collect();
	let cut: String = seen.trim().chars().take(longest).collect();
	let cut = cut.trim_end();
	if cut.is_empty() {
		return Err("no text of it empty".into());
	}
	Ok(cut.into())
}

impl Show {
	/// As an agent hands it in, for the one who changes the guardrail to hand it in again.
	pub(crate) fn as_handed_in(&self) -> Value {
		match self {
			Self::Colors(swatches) => {
				let swatches: Vec<Value> = swatches
					.iter()
					.map(|it| json!({ "name": it.name, "color": format!("#{:06x}", it.color) }))
					.collect();
				json!({ "colors": swatches })
			}
			Self::Letter { font, sizes } => json!({ "letter": { "font": font, "sizes": sizes } }),
			Self::Width { pixels, title } => {
				json!({ "width": { "pixels": pixels, "title": title } })
			}
			Self::Keyboard { field, button } => {
				json!({ "keyboard": { "field": field, "button": button } })
			}
		}
	}
}
