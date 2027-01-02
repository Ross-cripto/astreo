use std::{
	path::Path,
	sync::Arc,
	time::{Duration, SystemTime},
};

use super::*;
use crate::{
	Changes, Fate, FileChange,
	limits::{Act, Deed, GuardrailId, Hit, Place, tests::Computer},
};

macro_rules! output {
	($name:literal) => {
		include_str!(concat!("outputs/", $name, ".txt"))
	};
}

fn at(minute: u64) -> SystemTime {
	SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + minute * 60)
}

fn place() -> Place {
	Place {
		project: crate::ProjectId(1),
		copy: "/home/ana/copy".into(),
		folder: "/home/ana/copy".into(),
		home: "/home/ana".into(),
		writable: Vec::new(),
		branch: None,
		protected: Vec::new(),
	}
}

fn run(line: &str, exit: i32, output: &str) -> Option<Run> {
	run_at(0, line, exit, output)
}

fn run_at(minute: u64, line: &str, exit: i32, output: &str) -> Option<Run> {
	let when = (at(minute), at(minute) + Duration::from_secs(20));
	Run::new(line, &place(), when, Some(exit), output)
}

/// If it went well, and what it counted: tests that passed, failed and were left out, or errors and
/// warnings.
fn said(line: &str, exit: i32, output: &str) -> Option<(CheckKind, bool, Vec<u32>)> {
	let run = run(line, exit, output)?;
	assert_eq!(run.checks.len(), 1, "{line}");
	let check = &run.checks[0];
	let count = match check.count {
		None => vec![],
		Some(Count::Tests {
			passed,
			failed,
			skipped,
		}) => vec![passed, failed, skipped],
		Some(Count::Problems { errors, warnings }) => vec![errors, warnings],
	};
	Some((check.kind, check.good, count))
}

#[test]
fn what_each_tool_writes_is_read() {
	use CheckKind::{Lint, Tests, Types};
	let wrong: Vec<String> = [
		("npx jest", 1, output!("jest-bad"), Tests, false, vec![2, 1, 1]),
		("npx vitest run", 0, output!("vitest-ok"), Tests, true, vec![2, 0, 1]),
		("npx vitest run", 1, output!("vitest-bad"), Tests, false, vec![2, 1, 1]),
		("npx mocha", 0, output!("mocha-ok"), Tests, true, vec![2, 0, 1]),
		("npx mocha", 1, output!("mocha-bad"), Tests, false, vec![2, 1, 1]),
		("npx playwright test", 0, output!("playwright-ok"), Tests, true, vec![2, 0, 1]),
		("npx playwright test", 1, output!("playwright-bad"), Tests, false, vec![2, 1, 1]),
		("node --test", 0, output!("node-ok"), Tests, true, vec![2, 0, 1]),
		("node --test", 0, output!("node-tap"), Tests, true, vec![2, 0, 1]),
		("deno test", 0, output!("deno-ok"), Tests, true, vec![2, 0, 1]),
		("pytest", 0, output!("pytest-ok"), Tests, true, vec![2, 0, 1]),
		("python3 -m pytest -q", 1, output!("pytest-bad"), Tests, false, vec![2, 1, 1]),
		("python3 -m unittest", 1, output!("unittest-bad"), Tests, false, vec![1, 1, 1]),
		("cargo test", 0, output!("cargo-ok"), Tests, true, vec![3, 0, 1]),
		("cargo test", 101, output!("cargo-bad"), Tests, false, vec![1, 1, 0]),
		("go test ./...", 0, output!("go-ok"), Tests, true, vec![]),
		("go test ./...", 1, output!("go-bad"), Tests, false, vec![0, 1, 0]),
		("go test -v ./...", 1, output!("go-bad-v"), Tests, false, vec![2, 1, 1]),
		("bundle exec rspec", 1, output!("rspec-bad"), Tests, false, vec![1, 1, 1]),
		("bin/rails test", 0, output!("minitest-ok"), Tests, true, vec![1, 0, 1]),
		("vendor/bin/phpunit", 0, "OK (12 tests, 30 assertions)", Tests, true, vec![12, 0, 0]),
		(
			"vendor/bin/phpunit",
			1,
			"FAILURES!\nTests: 5, Assertions: 5, Failures: 1, Skipped: 1.",
			Tests,
			false,
			vec![3, 1, 1],
		),
		("vendor/bin/pest", 0, "  Tests:    1 skipped, 7 passed (19 assertions)", Tests, true, vec![7, 0, 1]),
		(
			"cargo nextest run",
			0,
			"     Summary [   0.210s] 9 tests run: 9 passed, 2 skipped",
			Tests,
			true,
			vec![9, 0, 2],
		),
		("bun test", 0, " 5 pass\n 0 fail\n 9 expect() calls\nRan 5 tests across 1 file. [12.00ms]", Tests, true, vec![5, 0, 0]),
		(
			"mvn test",
			0,
			"[INFO] Tests run: 4, Failures: 0, Errors: 0, Skipped: 0, Time elapsed: 0.05 s -- in RecetaTest\n[INFO] \n[INFO] Tests run: 4, Failures: 0, Errors: 0, Skipped: 1",
			Tests,
			true,
			vec![3, 0, 1],
		),
		(
			"dotnet test",
			1,
			"Failed!  - Failed:     1, Passed:     3, Skipped:     0, Total:     4, Duration: 12 ms - Recetas.dll (net9.0)",
			Tests,
			false,
			vec![3, 1, 0],
		),
		(
			"swift test",
			0,
			"Executed 2 tests, with 0 failures (0 unexpected) in 0.001 (0.002) seconds\nTest Suite 'All tests' passed\n\t Executed 3 tests, with 1 test skipped and 0 failures (0 unexpected) in 0.002 (0.003) seconds",
			Tests,
			true,
			vec![2, 0, 1],
		),
		("mix test", 1, "Finished in 0.03 seconds\n1 doctest, 3 tests, 1 failure", Tests, false, vec![3, 1, 0]),
		("ctest", 8, "80% tests passed, 1 tests failed out of 5", Tests, false, vec![4, 1, 0]),
		("flutter test", 1, "00:01 +1: a\n00:02 +3 ~1 -1: Some tests failed.", Tests, false, vec![3, 1, 1]),
		("npx tsc --noEmit", 2, output!("tsc-bad"), Types, false, vec![2, 0]),
		("npx tsc --noEmit --pretty", 2, output!("tsc-pretty"), Types, false, vec![2, 0]),
		("npx tsc --noEmit", 0, "", Types, true, vec![]),
		("mypy .", 1, output!("mypy-bad"), Types, false, vec![1, 0]),
		("mypy .", 0, output!("mypy-ok"), Types, true, vec![0, 0]),
		("pyright", 1, output!("pyright-bad"), Types, false, vec![1, 0]),
		("npx eslint .", 1, output!("eslint-bad"), Lint, false, vec![2, 1]),
		("npx biome check", 1, output!("biome-bad"), Lint, false, vec![1, 1]),
		("ruff check", 1, output!("ruff-bad"), Lint, false, vec![2, 0]),
		("cargo clippy", 0, output!("clippy-warn"), Lint, true, vec![0, 1]),
		("cargo clippy -- -D warnings", 101, output!("clippy-bad"), Lint, false, vec![1, 0]),
		("npx prettier --check .", 1, output!("prettier-bad"), Lint, false, vec![2, 0]),
	]
	.into_iter()
	.filter_map(|(line, exit, output, kind, good, count)| {
		let said = said(line, exit, output);
		let wanted = Some((kind, good, count));
		(said != wanted).then(|| format!("{line}: {said:?} and not {wanted:?}"))
	})
	.collect();
	assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn no_tests_prove_nothing() {
	for (line, exit, output) in [
		("npx jest", 1, output!("jest-none")),
		("pytest -k nothing", 5, output!("pytest-none")),
		("cargo test nothing", 0, output!("cargo-none")),
	] {
		assert!(
			said(line, exit, output).is_none_or(|(_, good, _)| !good),
			"{line}"
		);
	}
}

#[test]
fn tests_are_checked_only_if_they_were_seen() {
	let (ok, bad) = (output!("vitest-ok"), output!("vitest-bad"));
	let jest = "Tests:       5 passed, 5 total";
	let cargo = "test result: ok. 5 passed; 0 failed; 0 ignored";
	for (line, output) in [
		("npm test", ""),
		("npm test --if-present", ""),
		("npm test", "> app@1.0.0 test\n> echo ok\n\nok"),
		("make test", "done"),
		("npx jest", ""),
		("npx jest > out.txt 2>&1", ""),
		(
			"npx jest --passWithNoTests",
			"No tests found, exiting with code 0",
		),
		("npx vitest run", "No test files found, exiting with code 0"),
		("go test ./...", "?   \tapp\t[no test files]"),
		("go test -run x", "ok  \tapp\t0.1s [no tests to run]"),
		("mvn test", "[INFO] No tests to run."),
		("cargo test 2>&1 | grep 'test result' | head -1", cargo),
		("cargo test | head -50", cargo),
		(
			"cargo test >/dev/null 2>&1; echo 'test result: ok. 5 passed; 0 failed'",
			cargo,
		),
		("cargo test; echo \"$LAST\"", cargo),
		("false && npm test; echo 'Tests: 5 passed, 5 total'", jest),
		(
			"false && npm test; printf '%s: 5 passed, 5 total' Tests",
			jest,
		),
		("false && npm test; cat old.txt", jest),
		(
			"false && npm test; cat <<< 'Tests: 5 passed, 5 total'",
			jest,
		),
		("true || npm test; echo 'Tests: 5 passed, 5 total'", jest),
	] {
		let run = run(line, 0, output);
		assert!(
			run.is_none_or(|run| run.check(CheckKind::Tests).is_none()),
			"{line}"
		);
	}
	// A line with something that is not known is worth what its end says, and no more.
	let soft = said("./up.sh && npm test", 0, ok);
	assert_eq!(soft, Some((CheckKind::Tests, true, vec![])));
	assert_eq!(said("npm test | grep Tests", 0, ok), None);
	assert!(said("npm test | grep Tests", 0, bad).is_some_and(|(_, good, _)| !good));
	// What the other ones of the line say is known.
	for line in [
		"npm ci && npm test 2>&1 | tail -20; echo \"exit: $?\"",
		"npm test > out.txt 2>&1; tail -20 out.txt",
		"npm run lint; npm test | tee out.txt",
		"npm test && git add -A && git commit -m 'feat: sheets'",
	] {
		let count = run(line, 0, ok).and_then(|run| run.check(CheckKind::Tests)?.count);
		assert!(
			matches!(count, Some(Count::Tests { passed: 2, .. })),
			"{line}"
		);
	}
	// Cargo writes how it went for each part, and one of them was not built.
	let half =
		format!("{cargo}\nerror: could not compile `web` (test \"pdf\") due to 1 previous error");
	assert!(said("cargo test && git push", 101, &half).is_some_and(|(_, good, _)| !good));
	// It was stopped before its end.
	let when = (at(0), at(1));
	assert_eq!(
		Run::new("cargo test && git push", &place(), when, None, cargo),
		None
	);
	for (line, output) in [
		("npm run lint --if-present", ""),
		("npx tsc --noEmit; echo 'Found 0 errors'", "Found 0 errors"),
		("npm run build | grep built; true", "built in 2s"),
	] {
		assert_eq!(run(line, 0, output), None, "{line}");
	}
}

#[test]
fn only_what_checks_is_a_check() {
	let vitest = output!("vitest-ok");
	for line in [
		"echo 'Tests  148 passed (148)'",
		"cat log.txt",
		"grep -rn 'npm test' .",
		"npm install",
		"npm run dev",
		"npm test -- --help",
		"npx jest -u",
		"npx playwright test --list",
		"cargo test --no-run",
		"git commit -m 'npm test'",
		"node -e 'console.log(1)'",
	] {
		assert_eq!(run(line, 0, vitest), None, "{line}");
	}
	let kinds = |line: &str, output: &str| -> Vec<CheckKind> {
		run(line, 0, output).map_or_else(Vec::new, |run| {
			run.checks.iter().map(|check| check.kind).collect()
		})
	};
	assert_eq!(kinds("npm run typecheck", ""), [CheckKind::Types]);
	assert_eq!(kinds("pnpm --filter web lint", ""), [CheckKind::Lint]);
	assert_eq!(kinds("yarn build", ""), [CheckKind::Build]);
	assert_eq!(
		kinds("npm run typecheck && npm run lint && npm test", vitest),
		[CheckKind::Tests, CheckKind::Types, CheckKind::Lint]
	);
	// What the name does not say, the output does.
	assert_eq!(kinds("make ci", vitest), [CheckKind::Tests]);
	assert_eq!(kinds("make ci", "done"), []);
}

#[test]
fn the_end_of_a_line_is_not_always_the_end_of_the_tests() {
	let (ok, bad) = (output!("vitest-ok"), output!("vitest-bad"));
	let good = |line: &str, exit, output| {
		run(line, exit, output).and_then(|run| run.check(CheckKind::Tests).map(|check| check.good))
	};
	// `tail` and `echo` end well whatever the tests did.
	assert_eq!(good("npm test | tail -20", 0, bad), Some(false));
	assert_eq!(good("npm test; echo done", 0, bad), Some(false));
	assert_eq!(good("npm test || true", 0, bad), Some(false));
	assert_eq!(good("npm test | tail -20", 0, ok), Some(true));
	assert_eq!(good("npm test | tail -1", 0, "Duration 300ms"), None);
	assert_eq!(good("npm test || true", 0, ""), None);
	assert_eq!(good("npm test", 1, ok), Some(false));
	// The tests ended well, and what came after did not.
	assert_eq!(good("npm test && git push", 1, ok), Some(true));
	assert_eq!(good("cd app && npm test", 0, ok), Some(true));
}

#[test]
fn a_part_is_not_the_whole() {
	let whole = |line: &str| run(line, 0, output!("vitest-ok")).unwrap().checks[0].whole;
	assert!(whole("npm test"));
	assert!(whole("npx vitest run"));
	assert!(whole("npx vitest --run --coverage"));
	assert!(!whole("npx vitest run src/pdf.test.ts"));
	assert!(!whole("npx vitest run -t sheets"));
	assert!(!whole("npm test -- src/pdf.test.ts"));
	assert!(!whole("npm run test:unit"));
}

#[test]
fn only_the_end_of_a_long_output_is_kept() {
	let long = format!("{}\n{}", "ñ".repeat(40_000), output!("vitest-ok"));
	let run = run("npm test", 0, &long).unwrap();
	assert!(run.output.len() <= 32 * 1024 && run.output.contains("Tests"));
	assert!(!run.output.contains('\u{1b}'));
}

fn changes(files: &[&str]) -> Changes {
	let file = |path: &&str| {
		Arc::new(FileChange {
			path: (*path).into(),
			added: 10,
			removed: 2,
			read: false,
			rows: Vec::new(),
			fate: Fate::Modified,
			unshown: None,
			version: 0,
		})
	};
	Changes {
		files: files.iter().map(file).collect(),
	}
}

#[derive(Default)]
struct Story(Facts);

impl Story {
	fn edits(mut self, minute: u64, path: &str) -> Self {
		self.0.add(at(minute), What::Edited { path: path.into() });
		self
	}

	fn runs(mut self, minute: u64, line: &str, exit: i32, output: &str) -> Self {
		let run = run_at(minute, line, exit, output).unwrap();
		self.0.add(at(minute), What::Ran(Arc::new(run)));
		self
	}

	fn opens(mut self, minute: u64, name: &str, good: bool) -> Self {
		let opened = Opened {
			name: name.into(),
			good,
			previews: Vec::new(),
		};
		self.0.add(at(minute), What::Opened(opened));
		self
	}

	fn tells(mut self, minute: u64, json: &str) -> Self {
		let told = HandIn::read(json).unwrap();
		self.0.add(at(minute), What::HandedIn(Arc::new(told)));
		self
	}

	fn asks(mut self, minute: u64, key: Option<&str>) -> Self {
		let key = key.map(str::to_owned);
		self.0.add(at(minute), What::AskedToCheck { key });
		self
	}

	fn audit(&self) -> Audit {
		self.0.audit(&changes(&["src/pdf.ts", "src/sheet.css"]))
	}

	/// The names of what is checked and of what is not, in a few letters.
	fn sides(&self) -> (Vec<String>, Vec<String>) {
		let audit = self.audit();
		let checked = audit.checked.iter().map(|checked| match checked {
			Checked::Ran(proof) => proof.run.line.clone(),
			Checked::Claim { note, .. } => format!("«{}»", note.what),
			Checked::Opened(all) => format!("opened {}", all.len()),
			Checked::Guardrail(looked) => format!("holds {}", looked.guardrail.0),
		});
		let unchecked = audit.unchecked.iter().map(|doubt| match &doubt.doubt {
			Doubt::Said(note) => format!("said {}", note.what),
			Doubt::Unproven(note) => format!("unproven {}", note.what),
			Doubt::Old(proof) => format!("old {}", proof.run.line),
			Doubt::Failed(proof) => format!("failed {}", proof.run.line),
			Doubt::NothingRan => "nothing ran".into(),
			Doubt::Guardrail(looked) => format!("broken {}", looked.guardrail.0),
		});
		(checked.collect(), unchecked.collect())
	}
}

fn sides(checked: &[&str], unchecked: &[&str]) -> (Vec<String>, Vec<String>) {
	let owned = |list: &[&str]| list.iter().map(|text| (*text).to_owned()).collect();
	(owned(checked), owned(unchecked))
}

const OK: &str = output!("vitest-ok");
const BAD: &str = output!("vitest-bad");

#[test]
fn a_test_is_worth_until_the_code_changes() {
	let story = Story::default().edits(1, "src/pdf.ts");
	assert_eq!(story.sides(), sides(&[], &["nothing ran"]));
	let story = story.runs(2, "npm test", 0, OK);
	assert_eq!(story.sides(), sides(&["npm test"], &[]));
	let story = story.edits(3, "README.md");
	assert_eq!(story.sides(), sides(&["npm test"], &[]));
	let story = story.edits(4, "src/pdf.ts");
	assert_eq!(story.sides(), sides(&[], &["old npm test"]));
	let story = story.runs(5, "npm test", 1, BAD);
	assert_eq!(story.sides(), sides(&[], &["failed npm test"]));
	let story = story.edits(6, "src/pdf.ts").runs(7, "npm test", 0, OK);
	assert_eq!(story.sides(), sides(&["npm test"], &[]));
}

#[test]
fn a_change_while_the_tests_run_makes_them_old() {
	let mut story = Story::default().runs(2, "npm test", 0, OK);
	let during = at(2) + Duration::from_secs(5);
	let path = "src/pdf.ts".into();
	story.0.add(during, What::Edited { path });
	assert_eq!(story.sides(), sides(&[], &["old npm test"]));
}

#[test]
fn what_the_tests_write_themselves_does_not_make_them_old() {
	let edited = |seconds: u64, path: &str| {
		let mut story = Story::default().runs(2, "cargo test", 0, output!("cargo-ok"));
		let when = at(2) + Duration::from_secs(seconds);
		story.0.add(when, What::Edited { path: path.into() });
		story.sides()
	};
	let (fresh, old) = (sides(&["cargo test"], &[]), sides(&[], &["old cargo test"]));
	assert_eq!(edited(1, "Cargo.lock"), fresh);
	assert_eq!(edited(60, "Cargo.lock"), old);
	assert_eq!(edited(60, "docs/guide.md"), fresh);
	for path in [
		"src/license.rs",
		"src/notices.ts",
		"requirements.txt",
		"tests/data/a.md",
	] {
		assert_eq!(edited(60, path), old, "{path}");
	}
}

#[test]
fn a_part_does_not_hide_that_the_whole_is_old() {
	let one = "npx vitest run src/pdf.test.ts";
	let story = Story::default()
		.runs(1, "npx vitest run", 1, BAD)
		.edits(2, "src/pdf.ts")
		.runs(3, one, 0, OK);
	assert_eq!(story.sides(), sides(&[one], &["failed npx vitest run"]));
	let story = story.runs(4, "npx vitest run", 0, OK);
	assert_eq!(story.sides(), sides(&["npx vitest run"], &[]));
}

#[test]
fn what_the_agent_says_needs_a_proof() {
	let told = r#"{
		"checked": [
			{"what": "Hojas", "proof": ["npm test"]},
			{"what": "El PDF", "proof": ["./out/cocido.pdf"]},
			{"what": "A mano", "proof": ["I looked at it"]},
			{"what": "Sin prueba"},
			{"what": "Roto", "proof": ["out/roto.pdf"]}
		],
		"unchecked": [{"what": "Papel A5"}]
	}"#;
	let story = Story::default()
		.edits(1, "src/pdf.ts")
		.runs(2, "cd /home/ana/copy && npm test 2>&1 | tail -20", 0, OK)
		.opens(3, "out/cocido.pdf", true)
		.opens(3, "out/roto.pdf", false)
		.opens(3, "out/otro.pdf", true)
		.tells(4, told);
	assert_eq!(
		story.sides(),
		sides(
			&[
				"cd /home/ana/copy && npm test 2>&1 | tail -20",
				"«Hojas»",
				"«El PDF»",
				"opened 1"
			],
			&[
				"unproven A mano",
				"unproven Sin prueba",
				"unproven Roto",
				"said Papel A5"
			]
		)
	);
	// Everything it said is as old as what proved it.
	let (checked, unchecked) = story.edits(5, "src/pdf.ts").sides();
	assert!(checked.is_empty());
	assert!(unchecked.contains(&"unproven Hojas".into()));
}

#[test]
fn what_was_not_tried_stays_until_something_proves_it() {
	let story = Story::default()
		.edits(1, "src/pdf.ts")
		.runs(2, "npm test", 0, OK)
		.tells(
			3,
			r#"{"unchecked": [{"what": "Papel A5", "detail": "solo A4"}]}"#,
		)
		.asks(4, Some("papel a5"));
	let audit = story.audit();
	assert!(audit.unchecked[0].asked);
	let message = audit.ask_to_check(Some("papel a5")).unwrap();
	assert!(message.contains("- Papel A5: solo A4"), "{message}");
	assert_eq!(audit.ask_to_check(Some("other")), None);
	// It forgets it, or it says that what already ran proves it.
	let story = story.tells(5, "{}");
	assert_eq!(story.sides(), sides(&["npm test"], &["said Papel A5"]));
	assert!(!story.audit().unchecked[0].asked);
	let claim = r#"{"checked": [{"what": "papel A5.", "proof": ["npm test"]}]}"#;
	let story = story.tells(6, claim);
	assert_eq!(story.sides(), sides(&["npm test"], &["unproven papel A5."]));
	let story = story.runs(7, "npm test", 0, OK);
	assert_eq!(story.sides(), sides(&["npm test", "«papel A5.»"], &[]));
}

#[test]
fn the_title_has_only_words_of_the_person() {
	let title = |asked: &str| {
		let mut story = Story::default().tells(1, &format!(r#"{{"asked": "{asked}"}}"#));
		story.0.asked = "Quiero descargar cada receta en PDF, con la foto".into();
		story.audit().asked
	};
	assert_eq!(
		title("Descargar cada receta en PDF, con la foto"),
		"Descargar cada receta en PDF, con la foto"
	);
	assert_eq!(
		title("Descargar cada receta en Word"),
		"Quiero descargar cada receta en PDF, con la foto"
	);
}

#[test]
fn a_note_about_a_file_that_did_not_change_is_left_out() {
	let told = r#"{"changed": [
		{"what": "Hoja", "file": "./src/sheet.css"},
		{"what": "Seguridad", "file": "src/auth.ts"}
	]}"#;
	let changed = Story::default().tells(1, told).audit().changed;
	assert_eq!((changed.added, changed.removed), (20, 4));
	assert_eq!(changed.notes.len(), 1);
	assert_eq!(changed.notes[0].path, "src/sheet.css");
	assert_eq!(changed.others[0].path, "src/pdf.ts");
}

#[test]
fn a_limit_that_acts_again_and_again_is_told_once() {
	let hit = Hit {
		guardrail: Some(GuardrailId("leaving".into())),
		act: Act::Ask,
		deed: Deed::Command("npm publish".into()),
	};
	let mut facts = Facts::default();
	for minute in 1..4 {
		let hit = hit.clone();
		facts.add(at(minute), What::Limit { hit, allowed: None });
	}
	facts.answer(&hit, true);
	let limits = facts.audit(&Changes::default()).limits;
	assert_eq!(limits.len(), 1);
	assert_eq!(
		(limits[0].times, limits[0].at, limits[0].allowed),
		(3, at(3), Some(true))
	);
}

#[test]
fn it_is_known_when_the_agent_has_not_told_the_last_change() {
	let story = Story::default().edits(1, "src/pdf.ts");
	assert!(story.0.is_behind());
	let story = story.tells(2, "{}");
	assert!(!story.0.is_behind());
	assert!(story.edits(3, "src/pdf.ts").0.is_behind());
}

#[test]
fn a_hand_in_with_another_shape_is_not_read() {
	assert!(matches!(
		HandIn::read(r#"{"verified": true}"#),
		Err(BadHandIn::Wrong(_))
	));
	let long = format!(
		r#"{{"decided": [{{"what": "{}"}}]}}"#,
		"una palabra ".repeat(40)
	);
	let what = &HandIn::read(&long).unwrap().decided[0].what;
	assert!(what.chars().count() <= 61 && what.ends_with('…'), "{what}");
	assert!(HandIn::instructions(Path::new("/private/7")).contains("/private/7/audit.json"));
}

#[test]
fn only_a_plain_file_is_taken() {
	let computer = Computer::new();
	let folder = computer.folder.join("private");
	assert_eq!(handed_in(&folder, HandIn::FILE), Err(BadHandIn::Missing));
	let file = folder.join(HandIn::FILE);
	std::os::unix::fs::symlink(computer.folder.join("copy/.env"), &file).unwrap();
	assert_eq!(handed_in(&folder, HandIn::FILE), Err(BadHandIn::NotAFile));
	std::fs::remove_file(&file).unwrap();
	// Opening one of these waits until somebody writes in it.
	let name = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
	assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
	assert_eq!(handed_in(&folder, HandIn::FILE), Err(BadHandIn::NotAFile));
	std::fs::remove_file(&file).unwrap();
	std::fs::write(&file, " ".repeat(70_000)).unwrap();
	assert_eq!(handed_in(&folder, HandIn::FILE), Err(BadHandIn::TooLong));
	std::fs::write(&file, "{}").unwrap();
	assert_eq!(handed_in(&folder, HandIn::FILE), Ok("{}".into()));
}

#[test]
fn the_facts_are_the_same_after_they_are_saved() {
	let story = Story::default()
		.edits(1, "src/pdf.ts")
		.runs(2, "npm test", 0, OK)
		.opens(3, "out/a.pdf", true)
		.tells(4, r#"{"unchecked": [{"what": "Papel A5"}]}"#)
		.asks(5, None);
	let json = serde_json::to_string(&story.0).unwrap();
	assert_eq!(serde_json::from_str::<Facts>(&json).unwrap(), story.0);
}
