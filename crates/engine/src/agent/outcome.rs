/// How a command ended, in two words of what it printed: how many tests passed, or what went wrong.
pub(super) fn outcome(output: &str, good: bool) -> String {
	let output = without_colours(output);
	match tests(&output) {
		Some(Tests { failed: 0, passed }) if good => format!("{passed} passed"),
		Some(Tests { failed, .. }) if !good && failed > 0 => format!("{failed} failed"),
		_ if good => String::new(),
		_ => failure(&output),
	}
}

/// The last thing it said, which is where programs put the reason.
pub(super) fn failure(said: &str) -> String {
	const LONGEST: usize = 60;
	let lines = || {
		said.lines()
			.rev()
			.map(str::trim)
			.filter(|line| !line.is_empty() && !line.starts_with("```"))
	};
	let line = lines().next().unwrap_or_default();
	let mut short: String = line.chars().take(LONGEST).collect();
	if line.chars().count() > LONGEST {
		short.push('…');
	}
	short
}

#[derive(Clone, Copy)]
struct Tests {
	passed: u64,
	failed: u64,
}

fn tests(output: &str) -> Option<Tests> {
	let mut cargo: Option<Tests> = None;
	let mut last = None;
	for line in output.lines() {
		let (passed, failed) = (before(line, "passed"), before(line, "failed"));
		if passed.is_none() && failed.is_none() {
			continue;
		}
		let found = Tests {
			passed: passed.unwrap_or_default(),
			failed: failed.unwrap_or_default(),
		};
		if line.trim_start().starts_with("test result:") {
			// One line for each program of tests.
			let all = cargo.get_or_insert(Tests {
				passed: 0,
				failed: 0,
			});
			all.passed += found.passed;
			all.failed += found.failed;
		} else {
			last = Some(found);
		}
	}
	cargo.or(last)
}

/// The number before a word, as in `12 passed`.
fn before(line: &str, word: &str) -> Option<u64> {
	let mut previous = "";
	for it in line.split_whitespace() {
		if it.trim_matches(|it: char| !it.is_alphanumeric()) == word {
			return previous.parse().ok();
		}
		previous = it;
	}
	None
}

/// What a program said but for how long it took and when, which are never the same.
pub(super) fn without_times(said: &str) -> String {
	const UNITS: [&str; 7] = ["s", "ms", "sec", "secs", "seconds", "min", "minutes"];
	let said = without_colours(said);
	let words: Vec<&str> = said.split_whitespace().collect();
	let bare = |word: &str| -> String {
		let word = word.trim_matches(|it: char| !it.is_alphanumeric());
		word.to_lowercase()
	};
	let is_number = |word: &str| {
		word.starts_with(|it: char| it.is_ascii_digit())
			&& word
				.chars()
				.all(|it| it.is_ascii_digit() || ".,".contains(it))
	};
	let is_time = |at: usize| {
		let word = bare(words[at]);
		let unit = |word: &str| UNITS.contains(&word);
		let next = words.get(at + 1).map(|next| bare(next));
		let with_unit = word
			.trim_end_matches(|it: char| it.is_ascii_alphabetic())
			.len();
		let (number, its_unit) = word.split_at(with_unit);
		let is_clock =
			word.starts_with(|it: char| it.is_ascii_digit()) && word.matches(':').count() >= 2;
		is_clock
			|| is_number(number) && unit(its_unit)
			|| is_number(&word) && next.is_some_and(|next| unit(&next))
	};
	let kept: Vec<&str> = (0..words.len())
		.filter(|at| !is_time(*at))
		.map(|at| words[at])
		.collect();
	kept.join(" ")
}

/// Programs write colours for a terminal, which here would be noise.
pub(super) fn without_colours(text: &str) -> String {
	let mut clean = String::with_capacity(text.len());
	let mut rest = text.chars().peekable();
	while let Some(it) = rest.next() {
		match it {
			'\u{1b}' => match rest.next() {
				Some('[') => {
					rest.find(|it| ('\u{40}'..='\u{7e}').contains(it));
				}
				Some(']') => {
					while let Some(it) = rest.next() {
						if it == '\u{7}' || (it == '\u{1b}' && rest.next_if_eq(&'\\').is_some()) {
							break;
						}
					}
				}
				_ => {}
			},
			'\n' | '\t' => clean.push(it),
			it if it.is_control() => {}
			it => clean.push(it),
		}
	}
	clean
}

#[cfg(test)]
mod tests_of_outcome {
	use super::*;

	#[test]
	fn finds_how_the_tests_went() {
		let cargo = "test result: ok. 12 passed; 0 failed; 0 ignored\n\ntest result: ok. 3 passed; 0 failed; 1 ignored\n";
		assert_eq!(outcome(cargo, true), "15 passed");
		let cargo = "test result: FAILED. 12 passed; 2 failed; 0 ignored\nerror: test failed, to rerun pass `--lib`\n";
		assert_eq!(outcome(cargo, false), "2 failed");
		assert_eq!(
			outcome("===== 1 failed, 84 passed in 0.12s =====\n", false),
			"1 failed"
		);
		let vitest = " \u{1b}[2mTest Files\u{1b}[22m  \u{1b}[1m\u{1b}[32m3 passed\u{1b}[39m\u{1b}[22m (3)\n      Tests  21 passed (21)\n";
		assert_eq!(outcome(vitest, true), "21 passed");
		let jest = "Test Suites: 1 failed, 2 passed, 3 total\nTests:       4 failed, 20 passed, 24 total\n";
		assert_eq!(outcome(jest, false), "4 failed");
	}

	#[test]
	fn a_command_without_tests_only_says_what_went_wrong() {
		assert_eq!(outcome("a.txt\nb.txt\n", true), "");
		assert_eq!(
			outcome("cat: missing.txt: No such file\n\n", false),
			"cat: missing.txt: No such file"
		);
		assert_eq!(outcome("The check has passed\n", true), "");
		assert_eq!(failure(&"x".repeat(80)).chars().count(), 61);
	}

	#[test]
	fn the_time_it_took_does_not_make_it_another() {
		let first = "12:30:01 error[E0308]: 3 failed in 0.12s (took 1.5 seconds)";
		let again = "12:31:44 error[E0308]: 3 failed in 2.07s (took 9 seconds)";
		assert_eq!(without_times(first), without_times(again));
		let other = "12:31:44 error[E0308]: 2 failed in 2.07s (took 9 seconds)";
		assert_ne!(without_times(first), without_times(other));
	}

	#[test]
	fn takes_the_colours_away() {
		let text =
			"\u{1b}[1;31merror\u{1b}[0m: \u{1b}]8;;https://a.test\u{7}here\u{1b}]8;;\u{1b}\\\r\n";
		assert_eq!(without_colours(text), "error: here\n");
	}
}
