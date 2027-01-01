//! Time and the ways things move.

use std::time::{Duration, Instant};

use gpui::{EntityId, Window};

/// Seconds that only pass while the window is in front.
#[derive(Default)]
pub struct Clock {
	before: f32,
	since: Option<Instant>,
}

impl Clock {
	pub fn now(&self) -> f32 {
		self.before + self.since.map_or(0., |since| since.elapsed().as_secs_f32())
	}

	pub fn run(&mut self, on: bool) {
		self.before = self.now();
		self.since = on.then(Instant::now);
	}

	pub fn runs(&self) -> bool {
		self.since.is_some()
	}
}

/// Two frames closer than this look the same as one, and cost the double.
const CLOSEST: Duration = Duration::from_millis(10);

/// Paints the view again in a moment, 60 times per second or so, also where the screen has 120.
pub fn paint_again(view: EntityId, window: &Window) {
	wait_for_frame(view, Instant::now(), window);
}

fn wait_for_frame(view: EntityId, painted: Instant, window: &Window) {
	window.on_next_frame(move |window, cx| {
		if painted.elapsed() < CLOSEST {
			wait_for_frame(view, painted, window);
		} else {
			cx.notify(view);
		}
	});
}

/// Fast at first and soft at the end: how everything arrives in these screens.
pub fn arrive(share: f32) -> f32 {
	curve([0.16, 1., 0.3, 1.], share)
}

/// A little slower at the end, as things appear.
pub fn soften(share: f32) -> f32 {
	curve([0., 0., 0.58, 1.], share)
}

/// What CSS calls `cubic-bezier`.
fn curve([x1, y1, x2, y2]: [f32; 4], share: f32) -> f32 {
	let share = share.clamp(0., 1.);
	let along = |one: f32, two: f32, t: f32| {
		let left = 1. - t;
		3. * left * left * t * one + 3. * left * t * t * two + t * t * t
	};
	let (mut low, mut high) = (0., 1.);
	for _ in 0..20 {
		let middle = (low + high) / 2.;
		if along(x1, x2, middle) < share {
			low = middle;
		} else {
			high = middle;
		}
	}
	along(y1, y2, low)
}

/// A number that goes softly to where it is sent.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
	from: f32,
	to: f32,
	since: f32,
	seconds: f32,
}

impl Glide {
	pub fn new(value: f32, seconds: f32) -> Self {
		Self {
			from: value,
			to: value,
			since: f32::NEG_INFINITY,
			seconds,
		}
	}

	pub fn go(&mut self, to: f32, now: f32) {
		if self.to != to {
			(self.from, self.to, self.since) = (self.at(now), to, now);
		}
	}

	/// Goes there at once.
	pub fn jump(&mut self, to: f32) {
		*self = Self::new(to, self.seconds);
	}

	pub fn at(&self, now: f32) -> f32 {
		self.from + (self.to - self.from) * arrive((now - self.since) / self.seconds)
	}

	pub fn moves(&self, now: f32) -> bool {
		now - self.since < self.seconds
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn it_arrives_fast_and_stays() {
		assert_eq!(arrive(0.), 0.);
		assert!(arrive(0.3) > 0.8);
		assert!((arrive(1.) - 1.).abs() < 1e-4);
		assert!((soften(0.5) - 0.685).abs() < 2e-3, "as browsers do");
		let mut glide = Glide::new(1., 0.2);
		assert!(!glide.moves(0.));
		glide.go(2., 1.);
		glide.go(1., 1.05);
		assert!(glide.at(1.05) > 1., "it turns back from where it was");
		assert!((glide.at(2.) - 1.).abs() < 1e-3);
	}
}
