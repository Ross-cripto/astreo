//! Reads what tests, type checks, lints and builds write at the end.

use super::{CheckKind, Count};

/// What an output says of a kind of check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Seen {
	pub good: bool,
	pub count: Option<Count>,
	pub tools: Vec<&'static str>,
}

impl Seen {
	/// It ran and there was nothing to run.
	pub fn is_nothing(&self) -> bool {
		matches!(
			self.count,
			Some(Count::Tests {
				passed: 0,
				failed: 0,
				..
			})
		)
	}
}

pub(super) fn read(kind: CheckKind, output: &str) -> Option<Seen> {
	match kind {
		CheckKind::Tests => tests(output),
		CheckKind::Types | CheckKind::Lint => problems(output),
		CheckKind::Build => build(output),
	}
}

/// Without the codes that give colour and move the cursor.
pub(super) fn without_colors(text: &str) -> String {
	let mut plain = String::with_capacity(text.len());
	let mut letters = text.chars().peekable();
	while let Some(letter) = letters.next() {
		match letter {
			'\u{1b}' => match letters.next() {
				Some('[') => {
					letters.by_ref().find(|c| ('@'..='~').contains(c));
				}
				Some(']') => {
					while let Some(c) = letters.next() {
						if c == '\u{7}' || c == '\u{1b}' && letters.next_if_eq(&'\\').is_some() {
							break;
						}
					}
				}
				_ => {}
			},
			'\r' if letters.peek() != Some(&'\n') => plain.push('\n'),
			'\r' => {}
			_ => plain.push(letter),
		}
	}
	plain
}

#[derive(Default)]
struct Tests {
	passed: u32,
	failed: u32,
	skipped: u32,
	/// Something says how it went without a number.
	good: bool,
	bad: bool,
	/// Something says that there were none.
	none: bool,
	tools: Vec<&'static str>,
}

impl Tests {
	fn add(&mut self, tool: &'static str, passed: u32, failed: u32, skipped: u32) {
		self.passed = self.passed.saturating_add(passed);
		self.failed = self.failed.saturating_add(failed);
		self.skipped = self.skipped.saturating_add(skipped);
		if !self.tools.contains(&tool) {
			self.tools.push(tool);
		}
	}

	/// A line that says how many of each, such as `1 failed, 2 passed`.
	fn each(&mut self, tool: &'static str, line: &str) {
		let found = numbers(line);
		self.add(
			tool,
			sum(&found, PASSED),
			sum(&found, FAILED),
			sum(&found, SKIPPED),
		);
	}

	/// A line that says how many there are and how many of them did not pass.
	fn total(&mut self, tool: &'static str, total: u32, line: &str) {
		let found = numbers(line);
		let (failed, skipped) = (sum(&found, FAILED), sum(&found, SKIPPED));
		self.add(
			tool,
			total.saturating_sub(failed + skipped),
			failed,
			skipped,
		);
	}

	/// The same, when the name goes before the number: `Tests: 5, Failures: 1`.
	fn named(&mut self, tool: &'static str, total: u32, line: &str) {
		let found = named_numbers(line);
		let (failed, skipped) = (sum(&found, FAILED), sum(&found, SKIPPED));
		self.add(
			tool,
			total.saturating_sub(failed + skipped),
			failed,
			skipped,
		);
	}
}

const PASSED: &[&str] = &["passed", "passing", "pass", "xpassed", "flaky"];
const FAILED: &[&str] = &[
	"failed",
	"failing",
	"fail",
	"failure",
	"failures",
	"error",
	"errors",
	"interrupted",
	"cancelled",
	"unexpected successes",
];
const SKIPPED: &[&str] = &[
	"skipped",
	"skip",
	"skips",
	"pending",
	"pendings",
	"todo",
	"ignored",
	"xfailed",
	"incomplete",
	"expected failures",
];

/// What they write when they end without running one, which for some is to end well.
const NONE: &[&str] = &[
	"no tests found",
	"no test files",
	"no tests to run",
	"no tests ran",
	"no test suites found",
	"no specs found",
	"no test specified",
	"collected 0 items",
];

fn tests(output: &str) -> Option<Seen> {
	let mut all = Tests::default();
	// Written once for each part and once more for all of them: only the last one counts.
	let (mut swift, mut flutter, mut ran) = (None, None, None);
	for full in output.lines() {
		let line = full.trim();
		let lower = line.to_lowercase();
		all.none |= NONE.iter().any(|none| lower.contains(none));
		let first_number = || numbers(line).first().map_or(0, |(_, number)| *number);
		if let Some(rest) = line.strip_prefix("test result: ") {
			all.each("cargo", rest);
		} else if line.starts_with("error: could not compile") {
			// The ones that were already built may have gone well.
			all.add("cargo", 0, 0, 0);
			all.bad = true;
		} else if line.starts_with("Tests:") && line.contains(" total") {
			all.each("jest", line);
		} else if line.starts_with("Tests:") && line.ends_with("assertions)") {
			all.each("pest", line);
		} else if line.starts_with("Tests:") && line.contains("Assertions:") {
			all.named("phpunit", sum(&named_numbers(line), &["tests"]), line);
		} else if line.starts_with("OK (") && line.contains(" assertion") {
			all.add("phpunit", first_number(), 0, 0);
		} else if line.starts_with("Tests ") && line.ends_with(')')
			|| line.starts_with("Errors ") && all.tools.contains(&"vitest")
		{
			all.each("vitest", line);
		} else if is_counted(line, &["passing", "pending", "failing"]) {
			all.each("mocha", line);
		} else if line.starts_with("ok | ") || line.starts_with("FAILED | ") {
			all.each("deno", line);
		} else if let Some((_, rest)) = line
			.strip_prefix("Summary [")
			.and_then(|line| line.split_once("run:"))
		{
			all.each("nextest", rest);
		} else if is_pytest(line) {
			all.each("pytest", line);
		} else if is_counted(
			line,
			&["passed", "failed", "skipped", "flaky", "interrupted"],
		) {
			all.each("playwright", line);
		} else if is_counted(line, &["pass", "fail", "skip", "todo"]) {
			all.each("bun", line);
		} else if is_counted(line, &["test passed", "tests passed"]) {
			all.add("ava", first_number(), 0, 0);
		} else if is_counted(line, &["test failed", "tests failed"]) {
			all.add("ava", 0, first_number(), 0);
		} else if let Some(rest) = line.strip_prefix("# ").or_else(|| line.strip_prefix("ℹ ")) {
			if let Some((word, number)) = rest.split_once(' ')
				&& ["pass", "fail", "cancelled", "skipped", "todo"].contains(&word)
				&& number.parse::<u32>().is_ok()
			{
				all.each("node", &format!("{number} {word}"));
			}
		} else if line.starts_with("Ran ") && line.contains(" test") && line.contains(" in ") {
			ran = Some(first_number());
		} else if (line == "OK" || line.starts_with("OK (") || line.starts_with("FAILED ("))
			&& let Some(total) = ran.take()
		{
			all.named("unittest", total, line);
		} else if starts_with_number(line) && line.contains(" example") && line.contains(" failure")
		{
			all.total("rspec", first_number(), line);
		} else if line.starts_with("Executed ") && line.contains(" test") {
			swift = Some(line);
		} else if let Some((_, rest)) = line.split_once("Test run with ") {
			let total = numbers(rest).first().map_or(0, |(_, number)| *number);
			if rest.contains(" failed ") {
				all.bad = true;
				all.add("swift", 0, 1.min(total), 0);
			} else {
				all.add("swift", total, 0, 0);
			}
		} else if starts_with_number(line) && line.contains(" failure") {
			let found = numbers(line);
			let tool = if line.contains(" assertions, ") {
				"minitest"
			} else {
				"exunit"
			};
			let total = sum(
				&found,
				&["runs", "run", "tests", "test", "doctest", "doctests"],
			);
			all.total(tool, total, line);
		} else if line.contains("Tests run:") {
			// The ones with a time are of each class, and the one without is of all.
			if !line.contains("Time elapsed") {
				all.named("surefire", sum(&named_numbers(line), &["tests run"]), line);
			}
		} else if line.contains("Failed:") && line.contains("Passed:") && line.contains("Total:") {
			all.named("dotnet", sum(&named_numbers(line), &["total"]), line);
		} else if let Some((_, rest)) = line.split_once("% tests passed, ") {
			let failed = numbers(rest).first().map_or(0, |(_, number)| *number);
			let total = rest
				.rsplit_once("out of ")
				.and_then(|(_, total)| total.parse::<u32>().ok())
				.unwrap_or(0);
			all.add("ctest", total.saturating_sub(failed), failed, 0);
		} else if line.ends_with("All tests passed!") || line.ends_with("Some tests failed.") {
			flutter = Some(line);
		} else if starts_with_number(line) && line.contains(" tests completed, ") {
			all.total("gradle", first_number(), line);
		} else if full.starts_with("ok  \t") {
			if !full.contains("[no tests to run]") {
				all.add("go", 0, 0, 0);
				all.good = true;
			}
		} else if full.starts_with("FAIL\t") || full == "FAIL" {
			all.add("go", 0, 0, 0);
			all.bad = true;
		} else if let Some(rest) = full.strip_prefix("--- ") {
			match rest.split(' ').next() {
				Some("PASS:") => all.add("go", 1, 0, 0),
				Some("FAIL:") => all.add("go", 0, 1, 0),
				Some("SKIP:") => all.add("go", 0, 0, 1),
				_ => {}
			}
		}
	}
	if let Some((total, rest)) = swift.and_then(|line| line.split_once(" with ")) {
		// `Executed 3 tests, with 1 test skipped and 0 failures (0 unexpected) in 0.01 seconds`
		let total = numbers(total).first().map_or(0, |(_, number)| *number);
		let rest = numbers(rest);
		let (failed, skipped) = (sum(&rest, FAILED), sum(&rest, &["test", "tests"]));
		all.add(
			"swift",
			total.saturating_sub(failed + skipped),
			failed,
			skipped,
		);
	}
	if let Some(line) = flutter {
		// `00:02 +3 ~1 -1: Some tests failed.`
		let of = |sign: char| {
			line.split([' ', ':'])
				.find_map(|word| word.strip_prefix(sign)?.parse::<u32>().ok())
				.unwrap_or(0)
		};
		all.add("flutter", of('+'), of('-'), of('~'));
	}
	if all.tools.is_empty() && !all.none {
		return None;
	}
	let counted = all.passed + all.failed + all.skipped > 0;
	Some(Seen {
		good: !all.bad && all.failed == 0 && (all.passed > 0 || all.good),
		count: (counted || !all.good && !all.bad).then_some(Count::Tests {
			passed: all.passed,
			failed: all.failed,
			skipped: all.skipped,
		}),
		tools: all.tools,
	})
}

fn problems(output: &str) -> Option<Seen> {
	let (mut errors, mut warnings, mut lines_of_tsc) = (0u32, 0u32, 0u32);
	let mut tools: Vec<&'static str> = Vec::new();
	for line in output.lines().map(str::trim) {
		let found = numbers(line);
		let of = |words: &[&str]| sum(&found, words);
		let (wrong, warned) = (of(&["error", "errors"]), of(&["warning", "warnings"]));
		let (tool, wrong, warned) = if line.starts_with('✖') && line.contains(" problem") {
			("eslint", wrong, warned)
		} else if is_tsc_error(line) {
			lines_of_tsc += 1;
			continue;
		} else if line.contains(" previous error") {
			("cargo", of(&["previous"]).max(1), 0)
		} else if line.starts_with("warning: `") && line.contains(" generated ") {
			("cargo", 0, warned)
		} else if line.starts_with("Success: no issues found") {
			("mypy", 0, 0)
		} else if line == "All checks passed!" {
			("ruff", 0, 0)
		} else if line.contains(" inspected, ") {
			("rubocop", of(&["offense", "offenses"]), 0)
		} else if line.starts_with("[OK] No errors") || line.starts_with("[ERROR] Found ") {
			("phpstan", wrong, 0)
		} else if line.starts_with("All matched files use Prettier") {
			("prettier", 0, 0)
		} else if line.contains("Code style issues") {
			("prettier", of(&["file", "files"]).max(1), 0)
		} else if line == "0 issues." || line.ends_with(" issues:") || line.ends_with(" issue:") {
			("golangci-lint", of(&["issue", "issues"]), 0)
		} else if line.starts_with("svelte-check found ") {
			("svelte-check", wrong, warned)
		} else if line.starts_with("Found ")
			&& (line.contains(" error") || line.contains(" warning"))
		{
			// biome, ruff, mypy, oxlint and `tsc --pretty`.
			("other", wrong, warned)
		} else if starts_with_number(line) && line.contains(" error") && line.contains(" warning") {
			("pyright", wrong, warned)
		} else {
			continue;
		};
		errors = errors.saturating_add(wrong);
		warnings = warnings.saturating_add(warned);
		if !tools.contains(&tool) {
			tools.push(tool);
		}
	}
	if lines_of_tsc > 0 {
		// With colours it writes each one and then how many there are.
		errors = errors.max(lines_of_tsc);
		tools.push("tsc");
	}
	(!tools.is_empty()).then_some(Seen {
		good: errors == 0,
		count: Some(Count::Problems { errors, warnings }),
		tools,
	})
}

fn build(output: &str) -> Option<Seen> {
	let mut good = None;
	for line in output.lines().map(str::trim) {
		if line.contains("could not compile")
			|| line.to_lowercase().starts_with("build failed")
			|| line.starts_with("Failed to compile")
			|| line.contains("** BUILD FAILED **")
			|| line.contains("compiled with ") && line.contains(" error")
		{
			good = Some(false);
		} else if line.contains("built in ")
			|| line.contains("ompiled successfully")
			|| line.starts_with("Finished ") && line.contains(" target(s)")
			|| line.starts_with("BUILD SUCCESS")
			|| line.starts_with("Build succeeded")
			|| line.starts_with("Build complete!")
			|| line.contains("** BUILD SUCCEEDED **")
		{
			good = good.or(Some(true));
		}
	}
	good.map(|good| Seen {
		good,
		count: None,
		tools: Vec::new(),
	})
}

/// The numbers of a line, each with the word after it: `2 passed (1.2s)` is (passed, 2).
fn numbers(line: &str) -> Vec<(String, u32)> {
	let words: Vec<&str> = line
		.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '|' | ',' | ';' | '='))
		.filter(|word| !word.is_empty())
		.collect();
	words
		.windows(2)
		.filter_map(|two| {
			let number = two[0].parse().ok()?;
			let word = two[1].trim_matches(|c: char| !c.is_alphanumeric());
			Some((word.to_lowercase(), number))
		})
		.collect()
}

/// The numbers that come after their name: `Failures: 1, Skipped: 2` and `failures=1, skipped=2`.
fn named_numbers(line: &str) -> Vec<(String, u32)> {
	line.split([',', '(', ')'])
		.flat_map(|part| part.split(" - "))
		.filter_map(|part| {
			let (name, number) = part.rsplit_once([':', '='])?;
			let number = number.trim().trim_end_matches('.').parse().ok()?;
			// `[ERROR] Tests run: 3`
			let name = name.rsplit("] ").next()?.trim();
			Some((name.to_lowercase(), number))
		})
		.collect()
}

fn sum(found: &[(String, u32)], names: &[&str]) -> u32 {
	found
		.iter()
		.filter(|(name, _)| names.contains(&name.as_str()))
		.fold(0, |all, (_, number)| all.saturating_add(*number))
}

fn starts_with_number(line: &str) -> bool {
	line.starts_with(|c: char| c.is_ascii_digit())
}

/// A line that is only a number and one of the words, with the time after it at most.
fn is_counted(line: &str, words: &[&str]) -> bool {
	let Some((number, rest)) = line.split_once(' ') else {
		return false;
	};
	let word = match rest.split_once(" (") {
		Some((word, time)) if time.ends_with(')') => word,
		_ => rest,
	};
	number.parse::<u32>().is_ok() && words.contains(&word)
}

/// `=== 1 failed, 2 passed in 0.12s ===`, or without the lines with `-q`.
fn is_pytest(line: &str) -> bool {
	const WORDS: &[&str] = &[
		"passed",
		"failed",
		"skipped",
		"error",
		"errors",
		"warning",
		"warnings",
		"deselected",
		"xfailed",
		"xpassed",
		"rerun",
	];
	let line = line.trim_matches('=').trim();
	line.rsplit_once(" in ").is_some_and(|(counts, time)| {
		starts_with_number(time)
			&& counts.split(", ").all(|part| {
				part.split_once(' ').is_some_and(|(number, word)| {
					number.parse::<u32>().is_ok() && WORDS.contains(&word)
				})
			})
	})
}

fn is_tsc_error(line: &str) -> bool {
	line.split_once("error TS")
		.is_some_and(|(_, rest)| rest.starts_with(|c: char| c.is_ascii_digit()))
}
