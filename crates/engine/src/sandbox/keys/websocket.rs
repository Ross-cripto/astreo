//! A WebSocket with a host that has keys. What the task says goes as it is, and what comes is cleaned
//! message by message.

use std::{io, sync::Arc};

use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy, split};

use super::clean::Forms;

/// A whole message waits in memory until its end.
const LONGEST: usize = 16 * 1024 * 1024;

const CONTINUES: u8 = 0;
const CLOSES: u8 = 8;
const IS_LAST: u8 = 0x80;

pub(super) async fn join(task: OnUpgrade, host: OnUpgrade, forms: Arc<Forms>) {
	let Ok((task, host)) = tokio::try_join!(task, host) else {
		return;
	};
	let (mut from_task, mut to_task) = split(TokioIo::new(task));
	let (mut from_host, mut to_host) = split(TokioIo::new(host));
	// When either of them leaves there is nobody to talk to.
	tokio::select! {
		_ = copy(&mut from_task, &mut to_host) => {}
		_ = clean(&mut from_host, &mut to_task, &forms) => {}
	}
	let _ = to_host.shutdown().await;
	let _ = to_task.shutdown().await;
}

async fn clean(
	from: &mut (impl AsyncRead + Unpin),
	to: &mut (impl AsyncWrite + Unpin),
	forms: &Forms,
) -> io::Result<()> {
	// The pieces of a message arrive one by one, and a value can be cut between two.
	let mut message: Option<(u8, Vec<u8>)> = None;
	loop {
		let first = from.read_u8().await?;
		let (is_last, kind) = (first & IS_LAST != 0, first & 15);
		let length = from.read_u8().await?;
		// Nobody agreed to compress it, and a host never hides what it says.
		if first & 0x70 != 0 || length & 0x80 != 0 {
			return Err(io::ErrorKind::InvalidData.into());
		}
		let length = match length {
			126 => usize::from(from.read_u16().await?),
			127 => usize::try_from(from.read_u64().await?).unwrap_or(usize::MAX),
			length => usize::from(length),
		};
		let before = message.as_ref().map_or(0, |(_, text)| text.len());
		if length.saturating_add(before) > LONGEST {
			return Err(io::ErrorKind::OutOfMemory.into());
		}
		let mut text = vec![0; length];
		from.read_exact(&mut text).await?;

		// Those that control the connection come between the pieces of the others, and are whole.
		if kind >= CLOSES {
			if length > 125 || !is_last {
				return Err(io::ErrorKind::InvalidData.into());
			}
			forms.cover(&mut text);
			write(to, kind, &text).await?;
			continue;
		}
		let (kind, mut whole) = match (message.take(), kind) {
			(Some((kind, mut whole)), CONTINUES) => {
				whole.append(&mut text);
				(kind, whole)
			}
			(None, kind) if kind != CONTINUES => (kind, text),
			_ => return Err(io::ErrorKind::InvalidData.into()),
		};
		if is_last {
			forms.cover(&mut whole);
			write(to, kind, &whole).await?;
		} else {
			message = Some((kind, whole));
		}
	}
}

async fn write(to: &mut (impl AsyncWrite + Unpin), kind: u8, text: &[u8]) -> io::Result<()> {
	let mut out = vec![IS_LAST | kind];
	match text.len() {
		short @ 0..=125 => out.push(short as u8),
		medium @ 126..=0xffff => {
			out.push(126);
			out.extend_from_slice(&(medium as u16).to_be_bytes());
		}
		long => {
			out.push(127);
			out.extend_from_slice(&(long as u64).to_be_bytes());
		}
	}
	out.extend_from_slice(text);
	to.write_all(&out).await?;
	to.flush().await
}
