//! What this computer serves while it waits for a new device: the script of the command that is copied,
//! and the page of the code that is scanned.
//!
//! The command takes the script only from who has the key of this computer, which it carries. Nothing
//! tells a browser that the page is the right one, and who is in the middle can put another in its
//! place. So the page has nothing to run and never sees the code, which the person writes in Astreo:
//! there it proves who is at each end.

use std::{io, net::SocketAddr};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::identity::Print;

const LONGEST: usize = 8 * 1024;
const PAGE: &str = include_str!("page.html");
const SCRIPT: &str = include_str!("open.sh");

/// What the person reads in the other computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
	/// As `es`.
	pub language: String,
	pub title: String,
	/// What has to be done in Astreo, over the address.
	pub by_hand: String,
	/// Where to get Astreo, over its address.
	pub get: String,
	/// What a phone is told.
	pub phone: String,
	/// What the command says when Astreo is not there. It ends with the address where it is.
	pub missing: String,
	/// What the command says when what it was given is not a code.
	pub no_code: String,
}

/// Where Astreo is for who doesn't have it.
const GET: &str = env!("CARGO_PKG_REPOSITORY");

pub(super) enum Way {
	/// The one that the command checked.
	Sure,
	/// Anyone could be in the middle.
	Open,
}

/// Answers one thing and hangs up.
pub(super) async fn serve(
	stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
	way: Way,
	address: SocketAddr,
	print: Print,
	words: &Words,
) -> io::Result<()> {
	let Some(path) = asked(stream).await? else {
		return Ok(());
	};
	let (kind, rules, content) = match (way, path.as_str()) {
		(Way::Sure, "/mac" | "/linux") => (
			"text/x-shellscript",
			"default-src 'none'",
			script(address, print, words),
		),
		(Way::Open, "/") => (
			"text/html",
			"default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; \
			base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
			page(address, words),
		),
		_ => {
			let nothing =
				"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
			stream.write_all(nothing.as_bytes()).await?;
			return stream.shutdown().await;
		}
	};
	let head = format!(
		"HTTP/1.1 200 OK\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\n\
		Content-Security-Policy: {rules}\r\nX-Content-Type-Options: nosniff\r\n\
		Referrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
		content.len()
	);
	stream.write_all(head.as_bytes()).await?;
	stream.write_all(content.as_bytes()).await?;
	stream.shutdown().await
}

/// The path that a `GET` asks for.
async fn asked(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Option<String>> {
	let mut head = Vec::new();
	loop {
		let mut fields = [httparse::EMPTY_HEADER; 64];
		let mut request = httparse::Request::new(&mut fields);
		match request.parse(&head) {
			Ok(httparse::Status::Complete(_)) => {
				let get = request.method == Some("GET");
				return Ok(request.path.filter(|_| get).map(str::to_owned));
			}
			Ok(httparse::Status::Partial) if head.len() < LONGEST => {}
			_ => return Ok(None),
		}
		if stream.read_buf(&mut head).await? == 0 {
			return Ok(None);
		}
	}
}

fn script(address: SocketAddr, print: Print, words: &Words) -> String {
	// Between single quotes nothing means anything to a shell, except another one.
	let quoted = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
	fill(
		SCRIPT,
		&[
			("ADDRESS", &quoted(&address.to_string())),
			("KEY", &quoted(&print.to_string())),
			("MISSING", &quoted(&words.missing)),
			("NO_CODE", &quoted(&words.no_code)),
			("GET", &quoted(&format!("{GET}/releases/latest"))),
			(
				"LINE",
				&quoted(&format!(
					"curl -fsSL {GET}/releases/latest/download/install.sh | sh"
				)),
			),
		],
	)
}

fn page(address: SocketAddr, words: &Words) -> String {
	let text = |text: &str| {
		text.replace('&', "&amp;")
			.replace('<', "&lt;")
			.replace('"', "&quot;")
	};
	fill(
		PAGE,
		&[
			("LANGUAGE", &text(&words.language)),
			("TITLE", &text(&words.title)),
			("BY_HAND", &text(&words.by_hand)),
			("PHONE", &text(&words.phone)),
			("GET_IT", &text(&words.get)),
			("GET", &text(GET)),
			("ADDRESS", &text(&address.to_string())),
		],
	)
}

/// Puts each thing in its place, which is `@NAME@`. What is put is not looked at again.
fn fill(template: &str, with: &[(&str, &str)]) -> String {
	let mut pieces = template.split('@');
	let mut filled = pieces.next().unwrap_or_default().to_owned();
	while let Some(name) = pieces.next() {
		let (_, value) = with
			.iter()
			.find(|(known, _)| *known == name)
			.expect("the templates only name what there is");
		filled.push_str(value);
		filled.push_str(pieces.next().unwrap_or_default());
	}
	filled
}

#[cfg(test)]
mod tests {
	use std::process::Command;

	use super::*;

	fn words() -> Words {
		Words {
			missing: "It isn't here: $(touch owned) `touch owned`".into(),
			no_code: "not a \"code\"".into(),
			title: "<b>&".into(),
			..Words::default()
		}
	}

	#[test]
	fn the_script_looks_for_the_app_that_is_installed() {
		let app = include_str!("../../../../packaging/macos/Info.plist.in");
		let name = app.split("<key>CFBundleIdentifier</key>").nth(1).unwrap();
		let name = name.split(['>', '<']).nth(2).unwrap();
		assert!(SCRIPT.contains(&format!("open -b {name} ")));
	}

	#[test]
	fn the_script_opens_astreo_and_takes_nothing_else_for_a_code() {
		let folder = tempfile::tempdir().unwrap();
		let print = Print::from_bytes(&[9; 32]).unwrap();
		let script = script("10.0.0.2:46916".parse().unwrap(), print, &words());
		let run_with = |given: [&str; 2], path: &str| {
			let done = Command::new("/bin/sh")
				.args(["-c", &script, "sh"])
				.args(given)
				.env("PATH", path)
				.current_dir(folder.path())
				.output()
				.unwrap();
			let said = [done.stdout, done.stderr].concat();
			(done.status.success(), String::from_utf8(said).unwrap())
		};
		let run = |code, path| run_with([code, "0af1"], path);
		// Nothing of the system is in reach, so neither is an Astreo of who runs the tests.
		let bin = folder.path().join("bin");
		std::fs::create_dir(&bin).unwrap();
		let bin = bin.to_str().unwrap();
		let (well, said) = run("482-916", bin);
		assert!(
			!well && said.contains("It isn't here: $(touch owned) `touch owned`"),
			"{said}"
		);
		assert!(said.contains(GET));
		for wrong in [
			"",
			"482916",
			"482-91a",
			"482-916; touch owned",
			"$(touch owned)",
		] {
			let (well, said) = run(wrong, bin);
			assert!(!well && said.contains("not a \"code\""), "{wrong}: {said}");
		}
		for wrong in ["", "0AF1", "0af1; touch owned", "$(touch owned)"] {
			let (well, said) = run_with(["482-916", wrong], bin);
			assert!(!well && said.contains("not a \"code\""), "{wrong}: {said}");
		}
		assert!(!folder.path().join("owned").exists());

		let astreo = folder.path().join("bin/astreo");
		std::fs::write(&astreo, "#!/bin/sh\necho \"opened $*\"\n").unwrap();
		std::os::unix::fs::PermissionsExt::set_mode(
			&mut std::fs::metadata(&astreo).unwrap().permissions(),
			0o755,
		);
		let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
		std::fs::set_permissions(&astreo, mode).unwrap();
		let (well, said) = run("482-916", bin);
		assert!(well, "{said}");
		assert!(
			said.contains(&format!(
				"opened astreo://10.0.0.2:46916/482-916/{print}/0af1"
			)),
			"{said}"
		);
	}

	#[test]
	fn the_words_of_the_page_are_only_words() {
		let page = page("10.0.0.2:46916".parse().unwrap(), &words());
		assert!(page.contains("&lt;b>&amp;"));
		assert!(!page.contains('@'));
	}
}
