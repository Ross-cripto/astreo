/// How far along something is when `share` of its time has passed, as CSS's
/// `cubic-bezier(x1, y1, x2, y2)`. Past 1 it goes too far and comes back.
pub fn curve([x1, y1, x2, y2]: [f32; 4], share: f32) -> f32 {
	let share = share.clamp(0., 1.);
	let at = |a: f32, b: f32, t: f32| {
		3. * a * t * (1. - t).powi(2) + 3. * b * t * t * (1. - t) + t.powi(3)
	};
	let (mut low, mut high) = (0., 1.);
	for _ in 0..16 {
		let middle = (low + high) / 2.;
		if at(x1, x2, middle) < share {
			low = middle
		} else {
			high = middle
		}
	}
	at(y1, y2, (low + high) / 2.)
}

#[cfg(test)]
mod tests {
	use super::curve;

	#[test]
	fn a_curve_starts_and_ends_where_it_says() {
		for shape in [[0.6, 0., 0.2, 1.], [0.3, 1.5, 0.5, 1.], [0.16, 1., 0.3, 1.]] {
			assert!(curve(shape, 0.).abs() < 0.001);
			assert!((curve(shape, 1.) - 1.).abs() < 0.001);
			assert!((curve(shape, 7.) - 1.).abs() < 0.001);
		}
		let too_far = curve([0.3, 1.5, 0.5, 1.], 0.5);
		assert!(too_far > 1.02, "{too_far}");
		let steady = curve([0.25, 0.25, 0.75, 0.75], 0.5);
		assert!((steady - 0.5).abs() < 0.001);
	}
}
