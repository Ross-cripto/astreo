//! Every word of the app, in each language.
//!
//! A part of the app has its file here with [`texts!`], so two people can add words without
//! touching the same lines. Each text becomes a function: `text::sidebar::new_task(cx)`.

use gpui::{App, Global};

pub mod adding;
pub mod agents;
pub mod alerts;
pub mod app;
pub mod backgrounds;
pub mod board;
pub mod bots;
pub mod browser;
pub mod code;
pub mod common;
pub mod devices;
pub mod failure;
pub mod halt;
pub mod harness;
pub mod home;
pub mod preview;
pub mod project;
pub mod pull_request;
pub mod reaching;
pub mod review;
pub mod search;
pub mod secrets;
pub mod settings;
pub mod sidebar;
pub mod task;
pub mod terminal;
pub mod time;
pub mod upload;
pub mod usage;
pub mod welcome;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
	#[default]
	English,
	Spanish,
}

impl Global for Language {}

impl Language {
	pub fn of_the_system() -> Self {
		let spanish = sys_locale::get_locale().is_some_and(|locale| locale.starts_with("es"));
		if spanish {
			Self::Spanish
		} else {
			Self::English
		}
	}
}

impl From<astreo_engine::Language> for Language {
	fn from(chosen: astreo_engine::Language) -> Self {
		match chosen {
			astreo_engine::Language::System => Self::of_the_system(),
			astreo_engine::Language::Es => Self::Spanish,
			astreo_engine::Language::En => Self::English,
		}
	}
}

/// Takes the language of the system, until the settings say another.
pub fn init(cx: &mut App) {
	set_language(Language::of_the_system(), cx);
}

pub fn set_language(language: Language, cx: &mut App) {
	cx.set_global(language);
	cx.refresh_windows();
}

pub fn language(cx: &App) -> Language {
	cx.try_global().copied().unwrap_or_default()
}

/// Texts in English and Spanish:
///
/// ```ignore
/// texts! {
/// 	search = "Search" / "Buscar";
/// 	new_task_in(project: &str) = "New task in {project}" / "Nueva tarea en {project}";
/// 	files[count] = "1 file" | "{count} files" / "1 archivo" | "{count} archivos";
/// }
/// ```
macro_rules! texts {
	() => {};
	($name:ident = $en:literal / $es:literal; $($rest:tt)*) => {
		pub fn $name(cx: &gpui::App) -> &'static str {
			match $crate::text::language(cx) {
				$crate::text::Language::English => $en,
				$crate::text::Language::Spanish => $es,
			}
		}
		$crate::text::texts!($($rest)*);
	};
	($name:ident($($arg:ident: $type:ty),+) = $en:literal / $es:literal; $($rest:tt)*) => {
		pub fn $name($($arg: $type,)+ cx: &gpui::App) -> String {
			match $crate::text::language(cx) {
				$crate::text::Language::English => format!($en),
				$crate::text::Language::Spanish => format!($es),
			}
		}
		$crate::text::texts!($($rest)*);
	};
	($name:ident[$count:ident] = $en_one:literal | $en:literal / $es_one:literal | $es:literal; $($rest:tt)*) => {
		pub fn $name($count: usize, cx: &gpui::App) -> String {
			match ($crate::text::language(cx), $count) {
				($crate::text::Language::English, 1) => $en_one.to_owned(),
				($crate::text::Language::English, _) => format!($en),
				($crate::text::Language::Spanish, 1) => $es_one.to_owned(),
				($crate::text::Language::Spanish, _) => format!($es),
			}
		}
		$crate::text::texts!($($rest)*);
	};
}
pub(crate) use texts;

/// The text with its first letter as a capital.
pub fn capital(text: &str) -> String {
	let mut letters = text.chars();
	letters
		.next()
		.map(|first| first.to_uppercase().chain(letters).collect())
		.unwrap_or_default()
}

/// A text as it is searched: without capitals or accents, to find «límite» with «limite».
pub fn plain(text: &str) -> String {
	text.chars()
		.flat_map(char::to_lowercase)
		.map(|letter| match letter {
			'á' | 'à' => 'a',
			'é' | 'è' => 'e',
			'í' => 'i',
			'ó' | 'ò' => 'o',
			'ú' | 'ü' => 'u',
			'ñ' => 'n',
			other => other,
		})
		.collect()
}
