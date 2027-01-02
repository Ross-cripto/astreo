use std::{
	fs,
	io::{self, Read},
	path::Path,
	process::{Command, Stdio},
};

use sha2::{Digest, Sha256};

use super::ReleaseError;
use crate::computer::Apart;

/// `curl` comes with macOS and with nearly every Linux, and knows the proxies and certificates of
/// the computer. Only GET, no cookies, and a name that says nothing of who asks.
fn curl(url: &str, limit: u64) -> Command {
	let mut curl = Command::new("curl");
	// Plain HTTP only to this same computer, which is how it is tried.
	let protocols = if url.starts_with("http://127.0.0.1:") {
		"=http"
	} else {
		"=https"
	};
	// `-q` first: the person's own settings for curl are for other things.
	curl.args(["-q", "--fail", "--silent", "--location", "--retry", "2"])
		.args(["--proto", protocols])
		.args(["--user-agent", "Astreo"])
		.args(["--connect-timeout", "20", "--speed-limit", "1000"])
		.args(["--speed-time", "30"])
		.arg("--max-filesize")
		.arg(limit.to_string())
		.stdin(Stdio::null())
		.stderr(Stdio::null())
		.arg(url);
	curl
}

pub(super) fn text(url: &str, limit: u64) -> Result<String, ReleaseError> {
	let mut child = curl(url, limit)
		.stdout(Stdio::piped())
		.apart()
		.spawn()
		.map_err(|_| ReleaseError::Unreachable)?;
	let mut text = Vec::new();
	let read = match child.stdout.take() {
		// A server can send more than it says.
		Some(out) => out.take(limit + 1).read_to_end(&mut text),
		None => Ok(0),
	};
	if text.len() as u64 > limit {
		child.kill().ok();
	}
	let status = child.wait()?;
	read?;
	if !status.success() || text.len() as u64 > limit {
		return Err(ReleaseError::Unreachable);
	}
	String::from_utf8(text).map_err(|_| ReleaseError::Unexpected)
}

pub(super) fn file(url: &str, to: &Path, size: u64) -> Result<(), ReleaseError> {
	let status = curl(url, size)
		.arg("--output")
		.arg(to)
		.stdout(Stdio::null())
		.apart()
		.status();
	match status {
		Ok(status) if status.success() => Ok(()),
		_ => Err(ReleaseError::Unreachable),
	}
}

pub(super) fn sha256(file: &Path) -> io::Result<String> {
	let mut file = fs::File::open(file)?;
	let mut sum = Sha256::new();
	let mut piece = vec![0; 64 * 1024];
	loop {
		match file.read(&mut piece)? {
			0 => break,
			read => sum.update(&piece[..read]),
		}
	}
	Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
