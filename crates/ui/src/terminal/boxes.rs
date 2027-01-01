//! Box-drawing and block characters, painted by hand: a font leaves gaps between rows and cells.

use gpui::{
	BorderStyle, Bounds, Corners, Edges, Hsla, PathBuilder, Pixels, Window, fill, point, px, quad,
	size, transparent_black,
};

/// Lines from U+2500 to U+257F as the weight of the arm to the left, right, up and down: 1 light,
/// 2 heavy, 3 double. Dashes, arcs and diagonals are zero here and painted on their own.
const ARMS: [u16; 128] = [
	1100, 2200, 11, 22, 0, 0, 0, 0, 0, 0, 0, 0, 101, 201, 102, 202, // 2500
	1001, 2001, 1002, 2002, 110, 210, 120, 220, 1010, 2010, 1020, 2020, 111, 211, 121,
	112, // 2510
	122, 221, 212, 222, 1011, 2011, 1021, 1012, 1022, 2021, 2012, 2022, 1101, 2101, 1201,
	2201, // 2520
	1102, 2102, 1202, 2202, 1110, 2110, 1210, 2210, 1120, 2120, 1220, 2220, 1111, 2111, 1211,
	2211, // 2530
	1121, 1112, 1122, 2121, 1221, 2112, 1212, 2221, 2212, 2122, 1222, 2222, 0, 0, 0,
	0, // 2540
	3300, 33, 301, 103, 303, 3001, 1003, 3003, 310, 130, 330, 3010, 1030, 3030, 311,
	133, // 2550
	333, 3011, 1033, 3033, 3301, 1103, 3303, 3310, 1130, 3330, 3311, 1133, 3333, 0, 0,
	0, // 2560
	0, 0, 0, 0, 1000, 10, 100, 1, 2000, 20, 200, 2, 1200, 12, 2100, 21, // 2570
];

/// Paints `c` filling `cell`. False when it is not one of these and the font should draw it.
pub(super) fn paint(c: char, cell: Bounds<Pixels>, color: Hsla, window: &mut Window) -> bool {
	let code = c as u32;
	if !(0x2500..=0x259f).contains(&code) {
		return false;
	}
	// Everything in whole pixels of the screen, so neighbours meet.
	let scale = window.scale_factor();
	let device = |value: Pixels| (f32::from(value) * scale).round() as i32;
	let pen = Pen {
		left: device(cell.left()),
		top: device(cell.top()),
		width: device(cell.right()) - device(cell.left()),
		height: device(cell.bottom()) - device(cell.top()),
		light: (scale.round() as i32).max(1),
		scale,
		color,
	};
	match code {
		0x2580.. => pen.block(code, window),
		0x2504..=0x250b => {
			let parts = if code < 0x2508 { 3 } else { 4 };
			pen.dashes(parts, (code - 0x2504) % 4, window);
		}
		0x254c..=0x254f => pen.dashes(2, code - 0x254c, window),
		0x256d..=0x2570 => pen.arc(code, window),
		0x2571..=0x2573 => pen.diagonals(code, window),
		_ => pen.lines(ARMS[(code - 0x2500) as usize], window),
	}
	true
}

struct Pen {
	left: i32,
	top: i32,
	width: i32,
	height: i32,
	light: i32,
	scale: f32,
	color: Hsla,
}

impl Pen {
	fn pixels(&self, value: i32) -> Pixels {
		px(value as f32 / self.scale)
	}

	fn bounds(&self, left: i32, top: i32, right: i32, bottom: i32) -> Bounds<Pixels> {
		Bounds::new(
			point(self.pixels(self.left + left), self.pixels(self.top + top)),
			size(
				self.pixels((right - left).max(0)),
				self.pixels((bottom - top).max(0)),
			),
		)
	}

	/// A rectangle in pixels of the cell.
	fn rect(&self, left: i32, top: i32, right: i32, bottom: i32, window: &mut Window) {
		window.paint_quad(fill(self.bounds(left, top, right, bottom), self.color));
	}

	fn thickness(&self, weight: u16) -> i32 {
		if weight == 2 {
			self.light * 2
		} else {
			self.light
		}
	}

	fn lines(&self, arms: u16, window: &mut Window) {
		let [left, right, up, down] = [arms / 1000, arms / 100 % 10, arms / 10 % 10, arms % 10];
		// Each axis is painted as the other one turned, so the joints are written once.
		self.axis([left, right], [up, down], false, window);
		self.axis([up, down], [left, right], true, window);
	}

	/// The two arms of one axis: `along` the one before and after the centre, `across` the ones
	/// they may meet.
	fn axis(&self, along: [u16; 2], across: [u16; 2], vertical: bool, window: &mut Window) {
		let (length, breadth) = if vertical {
			(self.height, self.width)
		} else {
			(self.width, self.height)
		};
		let light = self.light;
		// Where a line of a thickness starts to sit in the middle.
		let start = |middle: i32, thickness: i32| (middle - thickness) / 2;
		let thickest = across
			.iter()
			.map(|&weight| match weight {
				0 => 0,
				3 => light * 3,
				weight => self.thickness(weight),
			})
			.max()
			.unwrap_or(0);
		let double_across = across.contains(&3);
		for (side, &weight) in along.iter().enumerate() {
			if weight == 0 {
				continue;
			}
			// Rails are told apart by which side of the centre they run: -1, 1, or 0 when single.
			let rails: &[i32] = if weight == 3 { &[-1, 1] } else { &[0] };
			for &rail in rails {
				let thickness = self.thickness(weight);
				let offset = start(breadth, thickness) + rail * light;
				// Where the arm stops, as a signed distance past the centre towards the far end,
				// in steps of one line: 1 is the far rail of a double, -1 the near one.
				let reach = if !double_across {
					None
				} else if weight == 3 {
					let same = across[((rail + 1) / 2) as usize] != 0;
					let other = across[((1 - rail) / 2) as usize] != 0;
					Some(if same {
						-1
					} else if other {
						1
					} else {
						0
					})
				} else if along[1 - side] != 0 {
					Some(0)
				} else if across[0] != 0 && across[1] != 0 {
					Some(-1)
				} else {
					Some(1)
				};
				let middle = start(length, light);
				let (from, to) = match (side, reach) {
					(0, Some(reach)) => (0, middle + reach * light + light),
					(1, Some(reach)) => (middle - reach * light, length),
					(0, None) => (0, start(length, thickest) + thickest.max(light)),
					(_, None) => (start(length, thickest.max(light)), length),
					_ => unreachable!("an axis has two sides"),
				};
				// With no line across, an arm ends just at the centre.
				let (from, to) = if thickest == 0 {
					match side {
						0 => (0, start(length, thickness) + thickness),
						_ => (start(length, thickness), length),
					}
				} else {
					(from, to)
				};
				if vertical {
					self.rect(offset, from, offset + thickness, to, window);
				} else {
					self.rect(from, offset, to, offset + thickness, window);
				}
			}
		}
	}

	/// `kind` is light across, heavy across, light down, heavy down.
	fn dashes(&self, parts: i32, kind: u32, window: &mut Window) {
		let thickness = self.thickness(if kind % 2 == 1 { 2 } else { 1 });
		let vertical = kind >= 2;
		let (length, breadth) = if vertical {
			(self.height, self.width)
		} else {
			(self.width, self.height)
		};
		let offset = (breadth - thickness) / 2;
		for part in 0..parts {
			let from = part * length / parts;
			let to = (part + 1) * length / parts;
			let to = to - ((to - from) / 3).max(1);
			if vertical {
				self.rect(offset, from, offset + thickness, to, window);
			} else {
				self.rect(from, offset, to, offset + thickness, window);
			}
		}
	}

	/// A rounded corner is two sides of a box whose other sides fall outside the cell.
	fn arc(&self, code: u32, window: &mut Window) {
		let light = self.light;
		let (x, y) = ((self.width - light) / 2, (self.height - light) / 2);
		let (right, down) = (
			matches!(code, 0x256d | 0x2570),
			matches!(code, 0x256d | 0x256e),
		);
		let (left_edge, right_edge) = if right {
			(x, self.width)
		} else {
			(0, x + light)
		};
		let (top_edge, bottom_edge) = if down {
			(y, self.height)
		} else {
			(0, y + light)
		};
		let radius = self.pixels(self.width.min(self.height) / 2);
		let width = self.pixels(light);
		let none = px(0.);
		let on = |wanted: bool, value: Pixels| if wanted { value } else { none };
		window.paint_quad(quad(
			self.bounds(left_edge, top_edge, right_edge, bottom_edge),
			Corners {
				top_left: on(right && down, radius),
				top_right: on(!right && down, radius),
				bottom_right: on(!right && !down, radius),
				bottom_left: on(right && !down, radius),
			},
			transparent_black(),
			Edges {
				top: on(down, width),
				bottom: on(!down, width),
				left: on(right, width),
				right: on(!right, width),
			},
			self.color,
			BorderStyle::Solid,
		));
	}

	fn diagonals(&self, code: u32, window: &mut Window) {
		let at = |x: i32, y: i32| point(self.pixels(self.left + x), self.pixels(self.top + y));
		let mut line = |from, to| {
			let mut path = PathBuilder::stroke(self.pixels(self.light));
			path.move_to(from);
			path.line_to(to);
			if let Ok(path) = path.build() {
				window.paint_path(path, self.color);
			}
		};
		if code != 0x2572 {
			line(at(0, self.height), at(self.width, 0));
		}
		if code != 0x2571 {
			line(at(0, 0), at(self.width, self.height));
		}
	}

	fn block(&self, code: u32, window: &mut Window) {
		let (width, height) = (self.width, self.height);
		let across = |eighths: u32| (width * eighths as i32 + 4) / 8;
		let down = |eighths: u32| (height * eighths as i32 + 4) / 8;
		match code {
			0x2580 => self.rect(0, 0, width, down(4), window),
			0x2581..=0x2588 => self.rect(0, height - down(code - 0x2580), width, height, window),
			0x2589..=0x258f => self.rect(0, 0, across(0x2590 - code), height, window),
			0x2590 => self.rect(across(4), 0, width, height, window),
			0x2591..=0x2593 => {
				let mut shade = self.color;
				shade.a *= (code - 0x2590) as f32 * 0.25;
				window.paint_quad(fill(self.bounds(0, 0, width, height), shade));
			}
			0x2594 => self.rect(0, 0, width, down(1), window),
			0x2595 => self.rect(width - across(1), 0, width, height, window),
			_ => {
				// Quadrants: upper left 1, upper right 2, lower left 4, lower right 8.
				let quadrants = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][(code - 0x2596) as usize];
				let (x, y) = (across(4), down(4));
				for (bit, left, top, right, bottom) in [
					(1, 0, 0, x, y),
					(2, x, 0, width, y),
					(4, 0, y, x, height),
					(8, x, y, width, height),
				] {
					if quadrants & bit != 0 {
						self.rect(left, top, right, bottom, window);
					}
				}
			}
		}
	}
}
