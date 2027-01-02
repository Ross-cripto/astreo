//! When an agent comes in by itself, and what of a task makes it come.
//!
//! What a task touches is told from the files and the lines it changed, always with the same rules.
//! Nobody is asked, so an agent that comes only for what it cares about costs nothing until then.

use serde::{Deserialize, Serialize};

use super::{Included, Specialist, Title};
use crate::{
	Changes, FileChange, LineChange, Row,
	audit::Role,
	limits::secrets,
	plan::{Delicate, pair, words},
};

/// When an agent looks at a task without anybody calling it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
	/// At the end of each task.
	AfterEach,
	/// At the end of the ones that touch this.
	Touches(Concern),
	/// Never: only with its name in a message.
	Called,
}

/// Something that only some tasks touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Concern {
	/// Who gets in, payments and keys.
	Access,
	/// What people see on the screen.
	Seen,
	/// The shape of what is stored.
	Data,
}

impl When {
	pub const ALL: [Self; 5] = [
		Self::AfterEach,
		Self::Touches(Concern::Access),
		Self::Touches(Concern::Seen),
		Self::Touches(Concern::Data),
		Self::Called,
	];

	/// True when it comes to a task that touched this.
	pub(crate) fn is_now(self, touched: &[Concern]) -> bool {
		match self {
			Self::AfterEach => true,
			Self::Touches(concern) => touched.contains(&concern),
			Self::Called => false,
		}
	}
}

impl Included {
	fn when(self) -> When {
		match self {
			Self::Reviewer | Self::Loupe | Self::Tribunal => When::AfterEach,
			Self::Security | Self::Deadbolt => When::Touches(Concern::Access),
			Self::Interface | Self::Contrast => When::Touches(Concern::Seen),
			Self::Archivist => When::Touches(Concern::Data),
			// The ones that write, and what takes long or is only wanted now and then.
			Self::Tests
			| Self::Documentation
			| Self::Proofreader
			| Self::Performance
			| Self::Lockpick => When::Called,
		}
	}
}

impl Specialist {
	/// What the person chose, or how it comes.
	pub fn when(&self) -> When {
		self.when.unwrap_or(match &self.title {
			Title::Included(which) => which.when(),
			Title::Own { .. } => When::Called,
		})
	}

	/// True when what was touched is what it was made for. The person can also bring it to what is not.
	pub(crate) fn answers_for(&self, touched: &[Concern]) -> bool {
		let made_for = match &self.title {
			Title::Included(which) => which.when(),
			Title::Own { .. } => self.when(),
		};
		made_for.is_now(touched)
	}
}

impl Concern {
	const ALL: [Self; 3] = [Self::Access, Self::Seen, Self::Data];

	/// What the changes of a task touch.
	pub(crate) fn of(changes: &Changes) -> Vec<Self> {
		let code = |file: &&std::sync::Arc<FileChange>| Role::of(&file.path) == Role::Code;
		let files: Vec<_> = changes.files.iter().filter(code).collect();
		Self::ALL
			.into_iter()
			.filter(|concern| files.iter().any(|file| concern.is_in(file)))
			.collect()
	}

	fn is_in(self, file: &FileChange) -> bool {
		let about = || Delicate::of(&file.path);
		match self {
			Self::Access => {
				let delicate = [Delicate::SignIn, Delicate::Payments];
				about().iter().any(|what| delicate.contains(what))
					|| changed(file).any(|line| opens(line) || !secrets(line).is_empty())
			}
			Self::Seen => is_seen(&file.path),
			Self::Data => about().contains(&Delicate::Data),
		}
	}
}

/// The lines that were added and the ones that were taken out: a check that is gone matters as much.
fn changed(file: &FileChange) -> impl Iterator<Item = &str> {
	file.rows.iter().filter_map(|row| match row {
		Row::Line(line) if line.change != LineChange::Same => Some(&*line.code.text),
		_ => None,
	})
}

/// True for a line about who gets in, payments or keys. Only words that are about nothing else:
/// `token` is also of a parser, and `session` of a terminal.
fn opens(line: &str) -> bool {
	let words = words(line);
	words.iter().any(|word| {
		matches!(
			word.as_str(),
			"login"
				| "logout"
				| "signin"
				| "signup"
				| "password"
				| "passwords"
				| "passwd"
				| "contrasena"
				| "contrasenas"
				| "jwt"
				| "oauth"
				| "oauth2"
				| "saml"
				| "csrf"
				| "cors"
				| "bcrypt"
				| "argon2"
				| "apikey"
				| "credential"
				| "credentials"
				| "credenciales"
				| "authenticate"
				| "authenticated"
				| "authorize"
				| "authorized"
				| "authorization"
				| "unauthorized"
				| "paypal"
				| "iban"
		)
	}) || pair(
		&words,
		&[
			("sign", "in"),
			("api", "key"),
			("private", "key"),
			("secret", "key"),
			("access", "token"),
			("refresh", "token"),
			("credit", "card"),
			("is", "admin"),
		],
	)
}

/// True for a file that decides what is on the screen.
fn is_seen(path: &str) -> bool {
	let end = path.rsplit_once('.').map_or("", |(_, end)| end);
	if matches!(
		end,
		"css"
			| "scss"
			| "sass"
			| "less"
			| "styl"
			| "html"
			| "htm"
			| "vue"
			| "svelte"
			| "astro"
			| "jsx"
			| "tsx"
			| "hbs"
			| "ejs"
			| "pug"
			| "njk"
			| "liquid"
			| "twig"
			| "erb"
			| "haml"
			| "xaml"
			| "storyboard"
			| "xib"
			| "qml"
			| "svg"
			| "png"
			| "jpg"
			| "jpeg"
			| "webp"
			| "avif"
			| "gif"
			| "ico"
			| "woff"
			| "woff2"
			| "ttf"
			| "otf"
	) {
		return true;
	}
	let words = words(path);
	let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
	has(&[
		"component",
		"components",
		"componentes",
		"view",
		"views",
		"vistas",
		"page",
		"pages",
		"paginas",
		"screen",
		"screens",
		"pantallas",
		"style",
		"styles",
		"estilos",
		"theme",
		"themes",
		"layout",
		"layouts",
		"template",
		"templates",
		"plantillas",
		"widget",
		"widgets",
		"ui",
		"locale",
		"locales",
		"i18n",
		"translations",
	]) && !has(&["api"])
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;

	use super::*;
	use crate::{CodeText, RowLine};

	fn touched(path: &str, lines: &[(LineChange, &str)]) -> Vec<Concern> {
		let row = |(change, text): &(LineChange, &str)| {
			Row::Line(RowLine {
				number: 1,
				change: *change,
				code: CodeText {
					text: (*text).into(),
					spans: Vec::new(),
				},
				words: Vec::new(),
			})
		};
		let file = FileChange {
			path: path.into(),
			added: 1,
			removed: 0,
			read: false,
			rows: lines.iter().map(row).collect(),
			fate: crate::Fate::Modified,
			unshown: None,
			version: 1,
		};
		Concern::of(&Changes {
			files: vec![Arc::new(file)],
		})
	}

	#[test]
	fn what_a_task_touches_is_told_from_its_paths() {
		assert_eq!(touched("src/auth/guard.ts", &[]), [Concern::Access]);
		assert_eq!(touched("src/billing/total.rs", &[]), [Concern::Access]);
		assert_eq!(touched("src/Button.tsx", &[]), [Concern::Seen]);
		assert_eq!(touched("src/screens/home.rs", &[]), [Concern::Seen]);
		assert_eq!(touched("db/migrations/0004.sql", &[]), [Concern::Data]);
		assert_eq!(
			touched("src/Login.tsx", &[]),
			[Concern::Access, Concern::Seen]
		);
		for plain in ["src/parse.rs", "pages/api/recipes.ts", "src/sum.py"] {
			assert_eq!(touched(plain, &[]), [], "{plain}");
		}
	}

	#[test]
	fn and_from_the_lines_that_changed() {
		use LineChange::{Added, Removed, Same};
		for line in [
			"if (!user.isAdmin) return",
			"const apiKey = read()",
			"await bcrypt.compare(given, kept)",
			"check_password(user)",
		] {
			assert_eq!(
				touched("src/run.ts", &[(Added, line)]),
				[Concern::Access],
				"{line}"
			);
			assert_eq!(touched("src/run.ts", &[(Removed, line)]), [Concern::Access]);
			assert_eq!(touched("src/run.ts", &[(Same, line)]), [], "{line}");
		}
		assert_eq!(touched("src/run.ts", &[(Added, "let token = next()")]), []);
	}

	#[test]
	fn a_test_and_a_document_touch_nothing() {
		let line = [(LineChange::Added, "login(password)")];
		assert_eq!(touched("tests/login.tsx", &line), []);
		assert_eq!(touched("docs/login.md", &line), []);
	}
}
