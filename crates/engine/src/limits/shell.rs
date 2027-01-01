//! Reads a command line as a shell would, without running anything.
//!
//! What depends on running something (`$(date)`, a variable nobody gave a value to) is kept as not
//! known, and a line that can't be followed at all is not [`Line::clear`]. Whoever reads the result
//! decides what is safe then.

use std::{
	collections::HashMap,
	panic,
	path::{Path, PathBuf},
};

use brush_parser::{
	Parser, ParserOptions, ast,
	word::{
		self, BraceExpressionMember, BraceExpressionOrText, Parameter, ParameterExpr, TildeExpr,
		WordPiece, WordPieceWithSource,
	},
};

use super::path;

const LONGEST: usize = 128 * 1024;
const DEEPEST: usize = 12;
const MOST_CALLS: usize = 400;
/// Nested brackets make the grammar slow long before they make sense.
const MOST_BRACKETS: usize = 40;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Word {
	/// What is known of it: all, or what comes before the first thing that is not.
	pub text: String,
	pub whole: bool,
	/// It has wildcards, which the shell will change for the names of files.
	pub glob: bool,
	/// It stands for things that are somewhere below this path.
	pub below: bool,
}

impl Word {
	pub fn known(text: impl Into<String>) -> Self {
		Self {
			text: text.into(),
			whole: true,
			..Self::default()
		}
	}

	pub fn unknown() -> Self {
		Self::default()
	}

	pub fn is(&self, text: &str) -> bool {
		self.whole && self.text == text
	}

	pub fn is_option(&self) -> bool {
		self.text.len() > 1 && self.text.starts_with('-')
	}
}

/// One program that the line runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Call {
	/// The program first, without what wraps it: `env A=b timeout 9 npm test` is `npm test`.
	pub words: Vec<Word>,
	/// Files that its redirections read and write.
	pub reads: Vec<Word>,
	pub writes: Vec<Word>,
	/// Where it runs, if it can be known.
	pub folder: Option<PathBuf>,
	/// If the line ended well, so did this.
	pub sure: bool,
}

impl Call {
	/// The name of the program, without its folder.
	pub fn program(&self) -> &str {
		self.words.first().map_or("", |word| {
			word.text.rsplit('/').next().unwrap_or(&word.text)
		})
	}

	pub fn args(&self) -> &[Word] {
		self.words.get(1..).unwrap_or_default()
	}
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Line {
	pub calls: Vec<Call>,
	/// False when part of it can't be followed, so it could do anything.
	pub clear: bool,
	/// It gives a value to a variable, which can change what any program does.
	pub sets: bool,
}

pub(crate) fn read(line: &str, folder: &Path, home: &Path) -> Line {
	// An agent can write anything, and a line that breaks the grammar must not take the engine with it.
	panic::catch_unwind(|| follow(line, folder, home)).unwrap_or(Line {
		calls: Vec::new(),
		clear: false,
		sets: false,
	})
}

fn follow(line: &str, folder: &Path, home: &Path) -> Line {
	let mut reader = Reader {
		calls: Vec::new(),
		clear: true,
		sets: false,
		home,
		folder: Some(folder.to_path_buf()),
		variables: HashMap::new(),
		pipefail: false,
		depth: 0,
	};
	reader.script(line, true);
	Line {
		calls: reader.calls,
		clear: reader.clear,
		sets: reader.sets,
	}
}

/// What a program gets to read from the one before it in a pipeline.
#[derive(Clone, Copy)]
enum Input<'a> {
	Nothing,
	Text,
	/// The names of files that are below these folders.
	Names(&'a [Word]),
}

struct Reader<'a> {
	calls: Vec<Call>,
	clear: bool,
	sets: bool,
	home: &'a Path,
	folder: Option<PathBuf>,
	variables: HashMap<String, Word>,
	pipefail: bool,
	depth: usize,
}

impl Reader<'_> {
	fn script(&mut self, text: &str, sure: bool) {
		if text.len() > LONGEST || self.depth >= DEEPEST || deepest_bracket(text) > MOST_BRACKETS {
			self.clear = false;
			return;
		}
		self.depth += 1;
		match Parser::new(text.as_bytes(), &ParserOptions::default()).parse_program() {
			Ok(program) => {
				let last = program.complete_commands.len().saturating_sub(1);
				for (position, list) in program.complete_commands.iter().enumerate() {
					self.list(list, sure && position == last);
				}
			}
			Err(_) => self.clear = false,
		}
		self.depth -= 1;
	}

	fn list(&mut self, list: &ast::CompoundList, sure: bool) {
		let last = list.0.len().saturating_sub(1);
		for (position, ast::CompoundListItem(chain, separator)) in list.0.iter().enumerate() {
			let waited = !matches!(separator, ast::SeparatorOperator::Async);
			self.chain(chain, sure && waited && position == last);
		}
	}

	fn chain(&mut self, chain: &ast::AndOrList, sure: bool) {
		let all_and = chain
			.additional
			.iter()
			.all(|next| matches!(next, ast::AndOr::And(_)));
		let sure = sure && all_and;
		self.pipeline(&chain.first, sure);
		for next in &chain.additional {
			match next {
				ast::AndOr::And(pipeline) => self.pipeline(pipeline, sure),
				ast::AndOr::Or(pipeline) => self.maybe(|reader| reader.pipeline(pipeline, false)),
			}
		}
	}

	/// What may run or not: what it gives a value to is no longer known after it.
	fn maybe(&mut self, read: impl FnOnce(&mut Self)) {
		let (variables, folder) = (self.variables.clone(), self.folder.clone());
		read(self);
		if self.folder != folder {
			self.folder = None;
		}
		for (name, value) in &mut self.variables {
			if variables.get(name) != Some(value) {
				*value = Word::unknown();
			}
		}
	}

	/// What runs in a shell of its own, and changes nothing out of it.
	fn apart(&mut self, read: impl FnOnce(&mut Self)) {
		let kept = (self.variables.clone(), self.folder.clone(), self.pipefail);
		read(self);
		(self.variables, self.folder, self.pipefail) = kept;
	}

	fn pipeline(&mut self, pipeline: &ast::Pipeline, sure: bool) {
		let sure = sure && !pipeline.bang;
		if let [only] = pipeline.seq.as_slice() {
			self.command(only, sure, Input::Nothing);
			return;
		}
		let mut listed: Option<Vec<Word>> = None;
		for (position, command) in pipeline.seq.iter().enumerate() {
			let sure = sure && (position + 1 == pipeline.seq.len() || self.pipefail);
			let first = self.calls.len();
			let input = match &listed {
				_ if position == 0 => Input::Nothing,
				Some(names) => Input::Names(names),
				None => Input::Text,
			};
			self.apart(|reader| reader.command(command, sure, input));
			listed = match &self.calls[first..] {
				[only] => lists(only, input),
				_ => None,
			};
		}
	}

	fn command(&mut self, command: &ast::Command, sure: bool, input: Input) {
		match command {
			ast::Command::Simple(simple) => self.simple(simple, sure, input),
			ast::Command::Compound(compound, redirects) => {
				let mut files = Files::default();
				for redirect in redirects.iter().flat_map(|list| &list.0) {
					self.redirect(redirect, &mut files);
				}
				self.only_files(files);
				self.compound(compound, sure);
			}
			ast::Command::Function(function) => {
				self.maybe(|reader| reader.compound(&function.body.0, false));
			}
		}
	}

	fn compound(&mut self, compound: &ast::CompoundCommand, sure: bool) {
		match compound {
			ast::CompoundCommand::BraceGroup(group) => self.list(&group.list, sure),
			ast::CompoundCommand::Subshell(shell) => {
				self.apart(|reader| reader.list(&shell.list, sure));
			}
			ast::CompoundCommand::ForClause(each) => {
				let values: Vec<Word> = each
					.values
					.iter()
					.flatten()
					.flat_map(|value| self.words(value))
					.collect();
				let values = if values.is_empty() || values.len() > 24 {
					vec![Word::unknown()]
				} else {
					values
				};
				self.maybe(|reader| {
					for value in values {
						reader.variables.insert(each.variable_name.clone(), value);
						reader.list(&each.body.list, false);
					}
				});
				self.variables
					.insert(each.variable_name.clone(), Word::unknown());
			}
			ast::CompoundCommand::ArithmeticForClause(each) => {
				self.maybe(|reader| reader.list(&each.body.list, false));
			}
			ast::CompoundCommand::WhileClause(each) | ast::CompoundCommand::UntilClause(each) => {
				self.maybe(|reader| {
					// Twice, because each turn starts with what the one before left.
					for _ in 0..2 {
						reader.list(&each.0, false);
						reader.list(&each.1.list, false);
					}
				});
			}
			ast::CompoundCommand::IfClause(choice) => {
				self.list(&choice.condition, false);
				self.maybe(|reader| reader.list(&choice.then, false));
				for other in choice.elses.iter().flatten() {
					self.maybe(|reader| {
						if let Some(condition) = &other.condition {
							reader.list(condition, false);
						}
						reader.list(&other.body, false);
					});
				}
			}
			ast::CompoundCommand::CaseClause(choice) => {
				self.words(&choice.value);
				for case in choice.cases.iter().filter_map(|case| case.cmd.as_ref()) {
					self.maybe(|reader| reader.list(case, false));
				}
			}
			ast::CompoundCommand::Coprocess(other) => {
				self.apart(|reader| reader.command(&other.body, false, Input::Nothing));
			}
			ast::CompoundCommand::ExtendedTest(test) => self.test(&test.expr),
			ast::CompoundCommand::Arithmetic(sum) => self.inside(&sum.expr.value),
		}
	}

	fn test(&mut self, test: &ast::ExtendedTestExpr) {
		match test {
			ast::ExtendedTestExpr::And(one, other) | ast::ExtendedTestExpr::Or(one, other) => {
				self.test(one);
				self.test(other);
			}
			ast::ExtendedTestExpr::Not(one) | ast::ExtendedTestExpr::Parenthesized(one) => {
				self.test(one);
			}
			ast::ExtendedTestExpr::UnaryTest(_, one) => {
				self.words(one);
			}
			ast::ExtendedTestExpr::BinaryTest(_, one, other) => {
				self.words(one);
				self.words(other);
			}
		}
	}

	fn simple(&mut self, simple: &ast::SimpleCommand, sure: bool, input: Input) {
		let mut words = Vec::new();
		let mut files = Files::default();
		let mut given = Vec::new();
		for item in simple.prefix.iter().flat_map(|prefix| &prefix.0) {
			match item {
				ast::CommandPrefixOrSuffixItem::AssignmentWord(assignment, _) => {
					given.push(self.assignment(assignment));
				}
				other => self.item(other, &mut words, &mut files),
			}
		}
		if let Some(name) = &simple.word_or_name {
			words.extend(self.words(name));
		}
		for item in simple.suffix.iter().flat_map(|suffix| &suffix.0) {
			self.item(item, &mut words, &mut files);
		}
		if words.is_empty() {
			self.variables.extend(given);
			self.only_files(files);
			return;
		}
		self.call(words, files, sure, input);
	}

	fn item(
		&mut self,
		item: &ast::CommandPrefixOrSuffixItem,
		words: &mut Vec<Word>,
		files: &mut Files,
	) {
		match item {
			ast::CommandPrefixOrSuffixItem::IoRedirect(redirect) => self.redirect(redirect, files),
			ast::CommandPrefixOrSuffixItem::Word(word)
			| ast::CommandPrefixOrSuffixItem::AssignmentWord(_, word) => words.extend(self.words(word)),
			ast::CommandPrefixOrSuffixItem::ProcessSubstitution(_, shell) => {
				self.apart(|reader| reader.list(&shell.list, false));
				words.push(Word::unknown());
			}
		}
	}

	fn assignment(&mut self, assignment: &ast::Assignment) -> (String, Word) {
		self.sets = true;
		let (name, mut value) = match (&assignment.name, &assignment.value) {
			(ast::AssignmentName::VariableName(name), ast::AssignmentValue::Scalar(value)) => {
				(name, self.one_word(value))
			}
			(
				ast::AssignmentName::VariableName(name)
				| ast::AssignmentName::ArrayElementName(name, _),
				value,
			) => {
				match value {
					ast::AssignmentValue::Scalar(value) => {
						self.words(value);
					}
					ast::AssignmentValue::Array(values) => {
						for (_, value) in values {
							self.words(value);
						}
					}
				}
				(name, Word::unknown())
			}
		};
		if assignment.append {
			value = Word::unknown();
		}
		(name.clone(), value)
	}

	fn redirect(&mut self, redirect: &ast::IoRedirect, files: &mut Files) {
		match redirect {
			ast::IoRedirect::File(_, kind, target) => match target {
				ast::IoFileRedirectTarget::Filename(file) => {
					let file = self.one_word(file);
					match kind {
						ast::IoFileRedirectKind::Read | ast::IoFileRedirectKind::DuplicateInput => {
							files.reads.push(file);
						}
						ast::IoFileRedirectKind::ReadAndWrite => {
							files.reads.push(file.clone());
							files.writes.push(file);
						}
						_ => files.writes.push(file),
					}
				}
				ast::IoFileRedirectTarget::Duplicate(to) => {
					let to = self.one_word(to);
					let number =
						to.whole && to.text.chars().all(|c| c.is_ascii_digit() || c == '-');
					if !number && matches!(kind, ast::IoFileRedirectKind::DuplicateOutput) {
						files.writes.push(to);
					}
				}
				ast::IoFileRedirectTarget::ProcessSubstitution(_, shell) => {
					self.apart(|reader| reader.list(&shell.list, false));
					files.input = Some(Word::unknown());
				}
				ast::IoFileRedirectTarget::Fd(_) => {}
			},
			ast::IoRedirect::HereDocument(_, document) => {
				if document.requires_expansion {
					self.inside(&document.doc.value);
				}
				files.input = Some(Word::known(document.doc.value.clone()));
			}
			ast::IoRedirect::HereString(_, text) => files.input = Some(self.one_word(text)),
			ast::IoRedirect::OutputAndError(file, _) => {
				let file = self.one_word(file);
				files.writes.push(file);
			}
		}
	}

	/// A redirection without a program still opens its files.
	fn only_files(&mut self, files: Files) {
		if !files.reads.is_empty() || !files.writes.is_empty() {
			self.push(Call {
				words: vec![Word::known(":")],
				reads: files.reads,
				writes: files.writes,
				folder: self.folder.clone(),
				sure: false,
			});
		}
	}

	fn push(&mut self, call: Call) {
		if self.calls.len() >= MOST_CALLS {
			self.clear = false;
		} else {
			self.calls.push(call);
		}
	}

	/// Takes away what only wraps another program, and follows what changes the shell itself.
	fn call(&mut self, mut words: Vec<Word>, files: Files, sure: bool, input: Input) {
		let folder = self.folder.clone();
		let mut elsewhere = false;
		let mut wrapped = 0;
		loop {
			let Some(program) = words.first() else {
				self.only_files(files);
				return;
			};
			if !program.whole || program.glob {
				self.clear = false;
				break;
			}
			wrapped += 1;
			if wrapped > DEEPEST {
				self.clear = false;
				break;
			}
			let name = program
				.text
				.rsplit('/')
				.next()
				.unwrap_or_default()
				.to_owned();
			let args = &words[1..];
			let rest = match name.as_str() {
				"command" | "builtin"
					if args.first().is_some_and(|arg| arg.text.starts_with("-")) =>
				{
					// `command -v git` only asks where it is.
					break;
				}
				"command" | "builtin" | "nohup" | "setsid" | "noglob" | "nocorrect"
				| "unbuffer" => 0,
				"exec" => options(args, &["-a"]),
				"nice" => options(args, &["-n", "--adjustment"]),
				"ionice" => options(args, &["-c", "-n", "-p", "--class", "--classdata"]),
				"stdbuf" => options(args, &["-i", "-o", "-e", "--input", "--output", "--error"]),
				"caffeinate" => options(args, &["-t", "-w"]),
				"arch" => options(args, &["-e", "-d"]),
				"time" | "gtime" => options(args, &["-f", "-o", "--format", "--output"]),
				"timeout" | "gtimeout" => {
					options(args, &["-s", "-k", "--signal", "--kill-after"]) + 1
				}
				"sudo" | "doas" => {
					self.push(Call {
						words: words.clone(),
						reads: Vec::new(),
						writes: Vec::new(),
						folder: self.folder.clone(),
						sure: false,
					});
					let skip = options(
						args,
						&["-u", "-g", "-h", "-p", "-C", "-T", "-U", "-D", "-R"],
					);
					let given = assignments(&args[skip.min(args.len())..]);
					self.sets |= given > 0;
					skip + given
				}
				"env" => {
					if args.iter().any(|arg| {
						arg.text.starts_with("-S") || arg.text.starts_with("--split-string")
					}) {
						self.clear = false;
						break;
					}
					let skip = options(args, &["-u", "-C", "-P", "--unset", "--chdir"]);
					if args[..skip.min(args.len())]
						.iter()
						.any(|arg| arg.text.starts_with("-C") || arg.text.starts_with("--chdir"))
					{
						self.folder = None;
						elsewhere = true;
					}
					let given = assignments(&args[skip.min(args.len())..]);
					self.sets |= given > 0;
					skip + given
				}
				"xargs" | "gxargs" => {
					let skip = options(
						args,
						&[
							"-I",
							"-J",
							"-L",
							"-n",
							"-P",
							"-R",
							"-S",
							"-s",
							"-d",
							"-E",
							"-a",
							"--max-args",
							"--max-procs",
							"--max-lines",
							"--replace",
							"--delimiter",
						],
					);
					let mark = args
						.iter()
						.position(|arg| arg.is("-I") || arg.is("-J"))
						.and_then(|at| args.get(at + 1))
						.map(|mark| mark.text.clone());
					let given = match input {
						Input::Names(names) => names.to_vec(),
						_ => vec![Word::unknown()],
					};
					let rest: Vec<Word> = args.get(skip..).unwrap_or_default().to_vec();
					if rest.is_empty() {
						break;
					}
					words = vec![Word::known("")];
					let marked = mark
						.filter(|mark| rest.iter().any(|word| word.text.contains(mark.as_str())));
					for word in rest {
						match &marked {
							Some(mark) if word.text == *mark => words.extend(given.iter().cloned()),
							Some(mark) if word.text.contains(mark.as_str()) => words.push(Word {
								text: word.text[..word.text.find(mark.as_str()).unwrap_or(0)]
									.into(),
								..Word::default()
							}),
							_ => words.push(word),
						}
					}
					if marked.is_none() {
						words.extend(given);
					}
					0
				}
				_ => break,
			};
			words.drain(..(rest + 1).min(words.len()));
		}
		self.known_call(words, files, sure, !matches!(input, Input::Nothing));
		if elsewhere {
			self.folder = folder;
		}
	}

	fn known_call(&mut self, words: Vec<Word>, files: Files, sure: bool, piped: bool) {
		if words.is_empty() {
			return;
		}
		let call = Call {
			words,
			reads: files.reads,
			writes: files.writes,
			folder: self.folder.clone(),
			sure,
		};
		let name = call.program().to_owned();
		let args = call.args().to_vec();
		match name.as_str() {
			"cd" | "pushd" => {
				let to = args.iter().find(|arg| !arg.is_option() && !arg.is("--"));
				self.folder = match to {
					None if name == "cd" && args.is_empty() => Some(self.home.to_path_buf()),
					Some(to) if to.whole && !to.glob && !to.text.is_empty() && !to.is("-") => {
						path::join(self.folder.as_deref(), &to.text)
					}
					_ => None,
				};
				return;
			}
			"popd" => {
				self.folder = None;
				return;
			}
			"set" => {
				if args.iter().any(|arg| arg.is("pipefail")) {
					self.pipefail = args.iter().any(|arg| arg.text.starts_with('-'));
				}
				return;
			}
			"export" | "declare" | "typeset" | "local" | "readonly" => {
				self.sets = true;
				for arg in &args {
					if let Some((name, value)) = arg.text.split_once('=') {
						let value = Word {
							text: value.into(),
							..arg.clone()
						};
						self.variables.insert(name.into(), value);
					}
				}
				return;
			}
			"unset" | "read" | "mapfile" | "readarray" | "getopts" => {
				self.sets = true;
				for arg in args.iter().filter(|arg| !arg.is_option()) {
					self.variables.insert(arg.text.clone(), Word::unknown());
				}
				return;
			}
			"eval" => {
				if args.iter().all(|arg| arg.whole && !arg.glob) {
					let text: Vec<&str> = args.iter().map(|arg| arg.text.as_str()).collect();
					self.script(&text.join(" "), sure);
				} else {
					self.clear = false;
				}
				return;
			}
			"sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "ash" => {
				self.shell(&args, files.input.as_ref(), sure, piped);
			}
			"find" | "gfind" | "fd" => self.find(&args, sure),
			_ => {}
		}
		self.push(call);
	}

	/// `sh -c "…"`, and a shell that reads what to run from what comes before it.
	fn shell(&mut self, args: &[Word], input: Option<&Word>, sure: bool, piped: bool) {
		let mut position = 0;
		let (mut script, mut reads) = (false, false);
		while let Some(arg) = args.get(position) {
			if !arg.whole {
				self.clear = false;
				return;
			}
			if arg.is_option() || arg.text.starts_with('+') {
				if !arg.text.starts_with("--") && arg.text.contains('c') {
					script = true;
				}
				reads |= arg.is("-s");
				if arg.is("-o") || arg.is("+o") || arg.is("-O") || arg.is("--rcfile") {
					position += 1;
				}
				position += 1;
			} else {
				break;
			}
		}
		let first = args.get(position);
		if script {
			match first {
				Some(text) if text.whole && !text.glob => {
					self.apart(|reader| reader.script(&text.text, sure));
				}
				Some(_) => self.clear = false,
				None => {}
			}
		} else if first.is_none() || reads {
			match input {
				Some(text) if text.whole => {
					self.apart(|reader| reader.script(&text.text, sure));
				}
				Some(_) => self.clear = false,
				None if piped => self.clear = false,
				None => {}
			}
		}
	}

	/// What `find` runs on each thing it finds.
	fn find(&mut self, args: &[Word], sure: bool) {
		let roots = find_roots(args);
		let mut rest = args;
		while let Some(at) = rest.iter().position(|arg| {
			["-exec", "-execdir", "-ok", "-okdir", "-x", "-X", "--exec"]
				.contains(&arg.text.as_str())
		}) {
			let inner = &rest[at + 1..];
			let end = inner
				.iter()
				.position(|arg| arg.is(";") || arg.is("+"))
				.unwrap_or(inner.len());
			let mut words = Vec::new();
			for word in &inner[..end] {
				if word.is("{}") {
					words.extend(roots.iter().cloned());
				} else if word.text.contains("{}") {
					words.push(Word::unknown());
				} else {
					words.push(word.clone());
				}
			}
			if !words.is_empty() {
				self.apart(|reader| reader.call(words, Files::default(), sure, Input::Nothing));
			}
			rest = &inner[end..];
		}
	}

	fn one_word(&mut self, word: &ast::Word) -> Word {
		let mut words = self.words(word);
		if words.len() == 1 {
			words.remove(0)
		} else {
			Word::unknown()
		}
	}

	fn words(&mut self, word: &ast::Word) -> Vec<Word> {
		let options = ParserOptions::default();
		let texts = match word::parse_brace_expansions(&word.value, &options) {
			Ok(Some(parts)) => match braces(&parts) {
				Some(texts) => texts,
				None => return vec![Word::unknown()],
			},
			_ => vec![word.value.clone()],
		};
		texts
			.iter()
			.map(|text| match word::parse(text, &options) {
				Ok(pieces) => {
					let mut word = Word {
						whole: true,
						..Word::default()
					};
					self.pieces(text, &pieces, false, &mut word);
					word
				}
				Err(_) => {
					self.clear = false;
					Word::unknown()
				}
			})
			.collect()
	}

	fn pieces(
		&mut self,
		source: &str,
		pieces: &[WordPieceWithSource],
		quoted: bool,
		word: &mut Word,
	) {
		for piece in pieces {
			let value = match &piece.piece {
				WordPiece::Text(text) => Word {
					glob: !quoted && has_wildcards(text),
					..Word::known(text.as_str())
				},
				WordPiece::SingleQuotedText(text) => Word::known(text.as_str()),
				WordPiece::AnsiCQuotedText(text) if !text.contains('\\') => {
					Word::known(text.as_str())
				}
				WordPiece::EscapeSequence(text) => {
					Word::known(text.strip_prefix('\\').unwrap_or(text).trim_matches('\n'))
				}
				WordPiece::DoubleQuotedSequence(inner)
				| WordPiece::GettextDoubleQuotedSequence(inner) => {
					self.pieces(source, inner, true, word);
					continue;
				}
				WordPiece::TildeExpansion(TildeExpr::Home) => {
					Word::known(self.home.to_string_lossy())
				}
				WordPiece::TildeExpansion(TildeExpr::WorkingDir) => self.here(),
				WordPiece::ParameterExpansion(ParameterExpr::Parameter {
					parameter: Parameter::Named(name),
					indirect: false,
				}) => {
					let value = self.variable(name);
					// Without quotes the shell would cut it in several words.
					if !quoted && value.text.contains(char::is_whitespace) {
						Word::unknown()
					} else {
						value
					}
				}
				WordPiece::CommandSubstitution(script)
				| WordPiece::BackquotedCommandSubstitution(script) => self.substitution(script),
				WordPiece::ArithmeticExpression(sum) => {
					self.inside(&sum.value);
					Word::unknown()
				}
				WordPiece::ParameterExpansion(_) => {
					let raw = source
						.get(piece.start_index..piece.end_index)
						.unwrap_or(source);
					if raw.contains("$(") || raw.contains('`') {
						self.clear = false;
					}
					Word::unknown()
				}
				_ => Word::unknown(),
			};
			if word.whole && word.text.len() + value.text.len() > LONGEST {
				// A variable made of itself over and over doubles each time.
				word.whole = false;
			} else if word.whole {
				word.text.push_str(&value.text);
				word.whole = value.whole;
				word.glob |= value.glob;
				word.below |= value.below;
			}
		}
	}

	/// Follows what runs inside a text that is not a word of a program.
	fn inside(&mut self, text: &str) {
		if !text.contains("$(") && !text.contains('`') {
			return;
		}
		match word::parse_heredoc(text, &ParserOptions::default()) {
			Ok(pieces) => self.pieces(text, &pieces, true, &mut Word::unknown()),
			Err(_) => self.clear = false,
		}
	}

	fn substitution(&mut self, script: &str) -> Word {
		let value = match script.trim() {
			"pwd" => return self.here(),
			_ => Word::unknown(),
		};
		self.apart(|reader| reader.script(script, false));
		value
	}

	fn here(&self) -> Word {
		self.folder.as_ref().map_or_else(Word::unknown, |folder| {
			Word::known(folder.to_string_lossy())
		})
	}

	fn variable(&self, name: &str) -> Word {
		match (self.variables.get(name), name) {
			(Some(value), _) => value.clone(),
			(None, "HOME") => Word::known(self.home.to_string_lossy()),
			(None, "PWD") => self.here(),
			_ => Word::unknown(),
		}
	}
}

fn has_wildcards(text: &str) -> bool {
	text.contains(['*', '?'])
		// `[` alone is a program.
		|| text
			.split_once('[')
			.is_some_and(|(_, rest)| rest.chars().skip(1).any(|c| c == ']'))
}

#[derive(Default)]
struct Files {
	reads: Vec<Word>,
	writes: Vec<Word>,
	/// The text the program reads, when the line itself has it.
	input: Option<Word>,
}

/// How many of the first words are options, with the values of those that take one apart.
pub(crate) fn options(args: &[Word], with_value: &[&str]) -> usize {
	let mut position = 0;
	while let Some(arg) = args.get(position) {
		if arg.is("--") {
			return position + 1;
		}
		if !arg.is_option() {
			break;
		}
		position += if with_value.contains(&arg.text.as_str()) {
			2
		} else {
			1
		};
	}
	position
}

fn assignments(args: &[Word]) -> usize {
	args.iter()
		.take_while(|arg| {
			arg.text.split_once('=').is_some_and(|(name, _)| {
				!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_')
			})
		})
		.count()
}

fn find_roots(args: &[Word]) -> Vec<Word> {
	let roots: Vec<Word> = args
		.iter()
		.take_while(|arg| !arg.text.starts_with(['-', '(', '!']))
		.map(|arg| Word {
			below: true,
			..arg.clone()
		})
		.collect();
	if roots.is_empty() {
		vec![Word {
			below: true,
			..Word::known(".")
		}]
	} else {
		roots
	}
}

/// Where the files are whose names a program writes, one by line.
fn lists(call: &Call, input: Input) -> Option<Vec<Word>> {
	let args = call.args();
	let passed_on = || match input {
		Input::Names(names) => Some(names.to_vec()),
		_ => None,
	};
	let here = || {
		Some(vec![Word {
			below: true,
			..Word::known(".")
		}])
	};
	match call.program() {
		"find" | "gfind" => Some(find_roots(args)),
		"grep" | "egrep" | "rg" | "ag" => {
			let only_names = args.iter().any(|arg| {
				arg.text == "--files-with-matches"
					|| arg.text == "--files"
					|| arg.is_option()
						&& !arg.text.starts_with("--")
						&& arg.text.contains(['l', 'L'])
			});
			if !only_names {
				return passed_on();
			}
			let places: Vec<Word> = args
				.iter()
				.filter(|arg| !arg.is_option())
				.skip(usize::from(!args.iter().any(|arg| arg.is("--files"))))
				.map(|arg| Word {
					below: true,
					..arg.clone()
				})
				.collect();
			if places.is_empty() {
				here()
			} else {
				Some(places)
			}
		}
		"git"
			if args
				.iter()
				.any(|arg| arg.is("ls-files") || arg.is("--name-only")) =>
		{
			here()
		}
		"head" | "tail" | "sort" | "uniq" => passed_on(),
		_ => None,
	}
}

/// All the words that `{a,b}` and `{1..3}` stand for, or nothing when they are too many.
fn braces(parts: &[BraceExpressionOrText]) -> Option<Vec<String>> {
	const MOST: usize = 64;
	let mut texts = vec![String::new()];
	for part in parts {
		let ends = match part {
			BraceExpressionOrText::Text(text) => vec![text.clone()],
			BraceExpressionOrText::Expr(members) => {
				let mut ends = Vec::new();
				for member in members {
					match member {
						BraceExpressionMember::Child(parts) => ends.extend(braces(parts)?),
						BraceExpressionMember::NumberSequence {
							start,
							end,
							increment: 1,
							zero_padded_width: None,
						} if start <= end && end - start < MOST as i64 => {
							ends.extend((*start..=*end).map(|number| number.to_string()));
						}
						_ => return None,
					}
				}
				ends
			}
		};
		if texts.len() * ends.len() > MOST {
			return None;
		}
		texts = texts
			.iter()
			.flat_map(|text| ends.iter().map(move |end| format!("{text}{end}")))
			.collect();
	}
	Some(texts)
}

fn deepest_bracket(text: &str) -> usize {
	let (mut now, mut deepest) = (0usize, 0);
	for c in text.chars() {
		match c {
			'(' | '{' => {
				now += 1;
				deepest = deepest.max(now);
			}
			')' | '}' => now = now.saturating_sub(1),
			_ => {}
		}
	}
	deepest
}
