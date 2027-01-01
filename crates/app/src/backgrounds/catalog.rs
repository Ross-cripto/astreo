//! The pictures that come with the app, and how each goes behind the window.

use gpui::{Hsla, rgb};

pub struct Group {
	pub name: &'static str,
	pub pictures: &'static [Picture],
}

#[derive(Clone, Copy)]
pub struct Picture {
	/// The name the settings keep.
	pub id: &'static str,
	pub name: &'static str,
	/// Who made it and when, or where the words are from.
	pub author: Option<&'static str>,
	pub full: &'static [u8],
	/// The one of the galleries.
	pub small: &'static [u8],
	/// Another cut, for what would not be told apart in a very small tile.
	pub closer: Option<&'static [u8]>,
	pub look: Look,
}

impl Picture {
	/// Drawn with lines, so it can be made for the exact pixels it goes on.
	pub fn is_lines(&self) -> bool {
		self.small.starts_with(b"<")
	}
}

impl PartialEq for Picture {
	fn eq(&self, other: &Self) -> bool {
		self.id == other.id
	}
}

/// How a picture goes behind the window.
#[derive(Clone, Copy, Debug)]
pub struct Look {
	pub place: Place,
	pub veil: Veil,
	/// How much the glass around the screen hides of it.
	pub frame: f32,
	/// Its greys lean to brown, and so does the glass over it.
	pub warm: bool,
	pub daylight: Daylight,
	pub drawing: Drawing,
	/// How strong the drawing is.
	pub faint: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum Place {
	/// Over the whole window; what does not fit goes out in this proportion by the top.
	Cover(f32),
	/// As wide as the window and this far from its top.
	Below(f32),
}

/// What darkens the top of a picture, where the words go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Veil {
	None,
	/// For a sky or a wall.
	Short,
	/// For what is light to its top.
	Tall,
	/// Hides the edge of one that does not reach the top.
	Edge,
}

/// What becomes of a picture, made for a dark window, in a light one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Daylight {
	/// What is drawn in light on dark goes the other way round, with its colours.
	Inverted,
	/// A scene gets the light it lost.
	Lifted,
	/// It never was dark.
	Same,
}

/// Where the drawing at the foot of a pane stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawing {
	/// In the middle, whole.
	Middle,
	/// From the right corner, bigger than the pane.
	Corner,
	/// The few words of the small one.
	Words,
}

/// A distance from the top of the window and how much the veil hides there.
pub type Stop = (f32, f32);

impl Veil {
	pub fn stops(self) -> &'static [Stop] {
		match self {
			Self::None => &[],
			Self::Short => &[(0., 0.84), (200., 0.74), (380., 0.22), (500., 0.)],
			Self::Tall => &[(0., 0.86), (210., 0.8), (420., 0.3), (560., 0.)],
			Self::Edge => &[(172., 1.), (230., 0.85), (360., 0.)],
		}
	}
}

impl Look {
	/// The same picture in a light window.
	pub fn in_daylight(mut self) -> Self {
		self.frame = self.frame.max(0.83);
		// Ink on a light pane shows more than light on a dark one.
		self.faint *= 0.83;
		if self.daylight != Daylight::Inverted && self.veil == Veil::None {
			self.veil = Veil::Short;
		}
		self
	}

	/// Behind the picture, and the colour of its veil and of the glass around the screen.
	pub fn base(&self, dark: bool) -> Hsla {
		rgb(if dark { 0x0a0908 } else { 0xf2f1ee }).into()
	}

	/// The glass of what floats over it.
	pub fn sheet(&self, dark: bool) -> Hsla {
		rgb(match (dark, self.warm) {
			(true, true) => 0x100e0c,
			(true, false) => 0x0d0e11,
			(false, true) => 0xf9f7f3,
			(false, false) => 0xf7f8fa,
		})
		.into()
	}
}

const PRINT: Look = Look {
	place: Place::Cover(0.5),
	veil: Veil::Tall,
	frame: 0.62,
	warm: false,
	daylight: Daylight::Lifted,
	drawing: Drawing::Middle,
	faint: 0.13,
};
const SCENE: Look = Look {
	veil: Veil::Short,
	drawing: Drawing::Corner,
	..PRINT
};
/// Something alone on black, with room for the words over it.
const ALONE: Look = Look {
	veil: Veil::None,
	daylight: Daylight::Inverted,
	drawing: Drawing::Corner,
	..PRINT
};
const WORDS: Look = Look {
	drawing: Drawing::Words,
	..ALONE
};

/// A photo of the person's, of which nothing is known.
pub const PHOTO: Look = Look {
	frame: 0.7,
	daylight: Daylight::Same,
	..PRINT
};

macro_rules! picture {
	($id:literal, $kind:literal, $name:literal, $author:expr, $look:expr) => {
		Picture {
			id: $id,
			name: $name,
			author: $author,
			full: include_bytes!(concat!("../../assets/backgrounds/", $id, ".", $kind)),
			small: include_bytes!(concat!("../../assets/backgrounds/", $id, "-small.", $kind)),
			closer: None,
			look: $look,
		}
	};
}

pub static GROUPS: [Group; 6] = [
	Group {
		name: "Architecture",
		pictures: &[
			picture!(
				"giza",
				"jpg",
				"Giza",
				Some("Francis Frith, 1857"),
				Look {
					place: Place::Cover(0.7),
					warm: true,
					..PRINT
				}
			),
			picture!(
				"karnak",
				"jpg",
				"Karnak",
				Some("Félix Teynard, 1851"),
				Look {
					place: Place::Cover(0.55),
					warm: true,
					..PRINT
				}
			),
			Picture {
				closer: Some(include_bytes!(
					"../../assets/backgrounds/paestum-closer.jpg"
				)),
				..picture!(
					"paestum",
					"jpg",
					"Paestum",
					Some("Piranesi, 18th century"),
					Look {
						place: Place::Below(168.),
						veil: Veil::Edge,
						warm: true,
						daylight: Daylight::Inverted,
						..PRINT
					}
				)
			},
			picture!(
				"colosseum",
				"jpg",
				"Colosseum",
				Some("Piranesi, 1776"),
				Look {
					place: Place::Cover(0.6),
					..PRINT
				}
			),
			picture!(
				"prisons",
				"jpg",
				"Prisons",
				Some("Piranesi, c. 1750"),
				PRINT
			),
			picture!(
				"boscoreale",
				"jpg",
				"Boscoreale",
				Some("Rome, 50–40 BC"),
				Look {
					place: Place::Cover(0.55),
					warm: true,
					..PRINT
				}
			),
		],
	},
	Group {
		name: "Sport",
		pictures: &[
			picture!(
				"rowing",
				"jpg",
				"Rowing",
				Some("Thomas Eakins, 1871"),
				Look {
					faint: 0.24,
					..SCENE
				}
			),
			picture!(
				"footrace",
				"jpg",
				"Footrace",
				Some("Amphora, c. 530 BC"),
				Look {
					faint: 0.2,
					..ALONE
				}
			),
			picture!(
				"boxing",
				"jpg",
				"Boxing",
				Some("George Bellows, 1909"),
				Look {
					daylight: Daylight::Lifted,
					faint: 0.17,
					..ALONE
				}
			),
			picture!(
				"horses",
				"jpg",
				"Horses",
				Some("Degas, c. 1885"),
				Look {
					faint: 0.24,
					..SCENE
				}
			),
			picture!(
				"skaters",
				"jpg",
				"Skaters",
				Some("Van den Berghe, c. 1615"),
				Look {
					faint: 0.22,
					..SCENE
				}
			),
		],
	},
	Group {
		name: "Claude",
		pictures: &[
			picture!(
				"sunrise",
				"svg",
				"Sunrise",
				None,
				Look {
					faint: 0.15,
					..ALONE
				}
			),
			picture!(
				"echoes",
				"svg",
				"Echoes",
				None,
				Look {
					faint: 0.15,
					..ALONE
				}
			),
			picture!(
				"close-up",
				"svg",
				"Close-up",
				None,
				Look {
					veil: Veil::Short,
					frame: 0.7,
					faint: 0.15,
					..ALONE
				}
			),
			picture!(
				"pattern",
				"svg",
				"Pattern",
				None,
				Look {
					faint: 0.22,
					..ALONE
				}
			),
		],
	},
	Group {
		name: "Quotes",
		pictures: &[
			picture!(
				"horace",
				"svg",
				"Horace",
				Some("Epistles I.2"),
				Look {
					faint: 0.085,
					..WORDS
				}
			),
			picture!(
				"gracian",
				"svg",
				"Gracián",
				Some("Oráculo manual, 105"),
				Look {
					faint: 0.075,
					..WORDS
				}
			),
			picture!(
				"machado",
				"svg",
				"Machado",
				Some("Campos de Castilla"),
				Look {
					faint: 0.085,
					..WORDS
				}
			),
			picture!(
				"sor-juana",
				"svg",
				"Sor Juana",
				Some("Respuesta, 1691"),
				Look {
					faint: 0.1,
					..WORDS
				}
			),
			picture!(
				"seneca",
				"svg",
				"Seneca",
				Some("Letters to Lucilius, 104"),
				Look {
					faint: 0.075,
					..WORDS
				}
			),
		],
	},
	Group {
		name: "Sky",
		pictures: &[
			picture!(
				"eclipse",
				"jpg",
				"Eclipse",
				Some("H. A. Lawrence, 1883"),
				Look {
					faint: 0.12,
					..ALONE
				}
			),
			picture!(
				"moon",
				"jpg",
				"Moon",
				Some("L. M. Rutherfurd, 1871"),
				Look {
					faint: 0.15,
					..ALONE
				}
			),
			picture!(
				"comet",
				"jpg",
				"Comet",
				Some("Johann Adam Seupel"),
				Look {
					daylight: Daylight::Inverted,
					faint: 0.15,
					..SCENE
				}
			),
			picture!(
				"constellations",
				"jpg",
				"Constellations",
				Some("Dürer, 1515"),
				Look {
					faint: 0.17,
					..ALONE
				}
			),
		],
	},
	Group {
		name: "Japan",
		pictures: &[
			picture!(
				"great-wave",
				"jpg",
				"Great Wave",
				Some("Hokusai, c. 1831"),
				Look {
					frame: 0.7,
					faint: 0.15,
					..SCENE
				}
			),
			picture!(
				"red-fuji",
				"jpg",
				"Red Fuji",
				Some("Hokusai, c. 1831"),
				Look {
					frame: 0.7,
					faint: 0.18,
					..SCENE
				}
			),
			picture!(
				"rain",
				"jpg",
				"Rain",
				Some("Hiroshige, c. 1835"),
				Look {
					faint: 0.18,
					..SCENE
				}
			),
			picture!(
				"ishiyama",
				"jpg",
				"Ishiyama",
				Some("Hiroshige, c. 1835"),
				Look {
					faint: 0.18,
					..SCENE
				}
			),
		],
	},
];

pub fn all() -> impl Iterator<Item = &'static Picture> {
	GROUPS.iter().flat_map(|group| group.pictures)
}

pub fn find(id: &str) -> Option<&'static Picture> {
	all().find(|picture| picture.id == id)
}
