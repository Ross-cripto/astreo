//! Several things on one connection at once: what is big goes in pieces, and waits for what is not.

use std::{
	collections::VecDeque,
	io,
	sync::{Mutex, MutexGuard, PoisonError},
	time::Duration,
};

use tokio::{
	io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
	sync::Notify,
	time::timeout,
};

/// In the order in which they go: nothing of one is sent while there is something of another before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lane {
	/// That something was heard. What came of it may take the place of what waits in another lane, and
	/// before this it would be there twice.
	Heard,
	/// What is asked and what is told.
	Talk,
	/// What is on the screens of the terminals, and what a page says.
	Live,
	/// What is long to read: code and changes.
	Long,
	/// What a page looks like.
	Pictures,
	Files,
}

const LANES: usize = 6;

impl Lane {
	const ALL: [Self; LANES] = [
		Self::Heard,
		Self::Talk,
		Self::Live,
		Self::Long,
		Self::Pictures,
		Self::Files,
	];
}

/// What goes at once, which is the most that something urgent waits for.
const PIECE: usize = 16 * 1024;
/// More than this is not something that either of them sends.
pub(super) const MOST: usize = 128 * 1024 * 1024;
/// Who has nothing to say says so this often, and who hears nothing for longer is alone.
pub(super) const BEAT: Duration = Duration::from_secs(4);
const SILENCE: Duration = Duration::from_secs(11);

const LAST: u8 = 0x80;
const NOTHING: u8 = 0x7f;

/// Something to send.
pub(super) trait Parcel {
	/// What was sent before in the same connection, for those that only say what changed.
	type Memory: Default;
	type Key: PartialEq;

	fn lane(&self) -> Lane;
	/// Of those with the same one only the last matters: it takes the place of one that waits.
	fn key(&self) -> Option<Self::Key>;
	/// Called when it goes, and not before. Without anything there was nothing to say.
	fn pack(self, memory: &mut Self::Memory) -> Option<Vec<u8>>;
}

type Waiting<P> = [VecDeque<(Option<<P as Parcel>::Key>, P)>; LANES];

/// What waits to be sent.
pub(super) struct Out<P: Parcel> {
	waiting: Mutex<Waiting<P>>,
	bell: Notify,
}

impl<P: Parcel> Default for Out<P> {
	fn default() -> Self {
		Self {
			waiting: Mutex::new(Default::default()),
			bell: Notify::new(),
		}
	}
}

impl<P: Parcel> Out<P> {
	fn lanes(&self) -> MutexGuard<'_, Waiting<P>> {
		self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
	}

	pub(super) fn put(&self, parcel: P) {
		let (lane, key) = (parcel.lane() as usize, parcel.key());
		let mut lanes = self.lanes();
		let same = key
			.as_ref()
			.and_then(|key| lanes[lane].iter().position(|it| it.0.as_ref() == Some(key)));
		match same {
			Some(at) => lanes[lane][at].1 = parcel,
			None => lanes[lane].push_back((key, parcel)),
		}
		drop(lanes);
		self.bell.notify_one();
	}

	/// What didn't go yet won't.
	pub(super) fn clear(&self) {
		*self.lanes() = Default::default();
	}

	fn take(&self, lane: Lane) -> Option<P> {
		self.lanes()[lane as usize]
			.pop_front()
			.map(|(_, parcel)| parcel)
	}

	/// Sends all that there is, and what comes, until the connection ends.
	pub(super) async fn send<W: AsyncWrite + Unpin>(&self, mut to: W) -> io::Result<()> {
		let mut memory = P::Memory::default();
		let mut going: [Option<(Vec<u8>, usize)>; LANES] = Default::default();
		loop {
			let next = Lane::ALL.into_iter().find(|lane| {
				let slot = &mut going[*lane as usize];
				while slot.is_none()
					&& let Some(parcel) = self.take(*lane)
				{
					// The other would hang up on one that is too big, and on the same one each time.
					let packed = parcel.pack(&mut memory);
					*slot = (packed.filter(|it| it.len() <= MOST)).map(|bytes| (bytes, 0));
				}
				slot.is_some()
			});
			let Some(lane) = next else {
				to.flush().await?;
				if timeout(BEAT, self.bell.notified()).await.is_err() {
					to.write_all(&[NOTHING, 0, 0, 0]).await?;
				}
				continue;
			};
			let slot = &mut going[lane as usize];
			let Some((bytes, sent)) = slot else {
				continue;
			};
			let piece = &bytes[*sent..bytes.len().min(*sent + PIECE)];
			*sent += piece.len();
			let is_last = *sent == bytes.len();
			let [_, length @ ..] = (piece.len() as u32).to_be_bytes();
			let mut head = [lane as u8, 0, 0, 0];
			head[0] |= if is_last { LAST } else { 0 };
			head[1..].copy_from_slice(&length);
			to.write_all(&head).await?;
			to.write_all(piece).await?;
			if is_last {
				*slot = None;
			}
		}
	}
}

/// Gives each thing that arrives, whole, until the connection ends or is silent for too long.
pub(super) async fn hear<R: AsyncRead + Unpin>(
	mut from: R,
	mut hear: impl FnMut(Vec<u8>) -> io::Result<()>,
) -> io::Result<()> {
	let mut coming: [Vec<u8>; LANES] = Default::default();
	loop {
		let mut head = [0; 4];
		timeout(SILENCE, from.read_exact(&mut head)).await??;
		let [kind, length @ ..] = head;
		if kind == NOTHING {
			continue;
		}
		let length = u32::from_be_bytes([0, length[0], length[1], length[2]]) as usize;
		let lane = coming.get_mut(usize::from(kind & !LAST));
		let lane = lane.ok_or(io::ErrorKind::InvalidData)?;
		let before = lane.len();
		if length > PIECE || before + length > MOST {
			return Err(io::ErrorKind::InvalidData.into());
		}
		lane.resize(before + length, 0);
		timeout(SILENCE, from.read_exact(&mut lane[before..])).await??;
		if kind & LAST != 0 {
			hear(std::mem::take(lane))?;
		}
	}
}

#[cfg(test)]
mod tests {
	use std::{cell::RefCell, rc::Rc};

	use super::*;

	struct Thing(Lane, Option<u8>, Vec<u8>);

	impl Parcel for Thing {
		type Memory = ();
		type Key = u8;

		fn lane(&self) -> Lane {
			self.0
		}

		fn key(&self) -> Option<u8> {
			self.1
		}

		fn pack(self, (): &mut ()) -> Option<Vec<u8>> {
			Some(self.2)
		}
	}

	#[tokio::test(flavor = "current_thread")]
	async fn what_is_big_lets_the_rest_go_first() {
		let (here, there) = tokio::io::duplex(8 * 1024);
		let out = Out::default();
		out.put(Thing(Lane::Files, None, vec![1; 4 * 1024 * 1024]));
		out.put(Thing(Lane::Pictures, Some(1), vec![2; 100]));
		out.put(Thing(Lane::Pictures, Some(1), vec![3; 100]));
		let came = Rc::new(RefCell::new(Vec::new()));
		let hearing = hear(there, |bytes| {
			came.borrow_mut().push((bytes[0], bytes.len()));
			// It is asked for with the file half way.
			if came.borrow().len() == 1 {
				out.put(Thing(Lane::Talk, None, vec![4; 40_000]));
			}
			match came.borrow().len() {
				3 => Err(io::ErrorKind::Other.into()),
				_ => Ok(()),
			}
		});
		tokio::select! {
			sent = out.send(here) => panic!("{sent:?}"),
			_ = hearing => {}
		}
		let whole = [(3, 100), (4, 40_000), (1, 4 * 1024 * 1024)];
		assert_eq!(*came.borrow(), whole);
	}

	#[tokio::test(flavor = "current_thread", start_paused = true)]
	async fn who_says_nothing_is_there_and_who_is_gone_is_not() {
		let (here, there) = tokio::io::duplex(1024);
		let out = Out::<Thing>::default();
		let quiet = async {
			tokio::select! {
				sent = out.send(here) => sent,
				() = tokio::time::sleep(Duration::from_secs(60)) => Ok(()),
			}
		};
		let (quiet, heard) = tokio::join!(quiet, async {
			let start = tokio::time::Instant::now();
			let heard = hear(there, |_| Ok(())).await;
			(start.elapsed(), heard.map_err(|error| error.kind()))
		});
		quiet.unwrap();
		assert!(heard.0 >= Duration::from_secs(60), "{heard:?}");
		// It was let go, not silent.
		assert_eq!(heard.1, Err(io::ErrorKind::UnexpectedEof));
	}
}
