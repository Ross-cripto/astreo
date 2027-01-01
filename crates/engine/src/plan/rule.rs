use std::{fmt::Write, path::Path};

use serde::{Deserialize, Serialize};

use super::{Plan, PlanState};
use crate::{
	audit::Role,
	limits::{self, Attempt, Place, path, programs::behind, shell},
};

/// When a plan has to be approved before anything is written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRule {
	/// From this many files on.
	pub files: usize,
	pub touches: Vec<Delicate>,
}

/// Parts of a project where a mistake is expensive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delicate {
	/// Migrations and schemas of what is stored.
	Data,
	SignIn,
	Payments,
}

/// Why a plan is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
	Files(usize),
	Touches(Delicate),
}

/// Why something is not written yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Halt {
	/// There is a plan, and the person has not said yes.
	NotApproved,
	/// It goes past what needs no plan, or past the one that was approved.
	Past(Reason),
}

impl Default for PlanRule {
	fn default() -> Self {
		Self {
			files: 10,
			touches: Delicate::ALL.into(),
		}
	}
}

impl PlanRule {
	/// Looked at before each thing the agent does, with the files that the task has changed so far.
	/// Reading is always free, and so is writing out of the project, which is for the limits.
	pub fn halts(
		&self,
		plan: Option<&Plan>,
		touched: &[String],
		place: &Place,
		attempt: &Attempt,
	) -> Option<Halt> {
		let (next, migrates) = match attempt {
			Attempt::Run(line) => (limits::writes(line, place), migrates(line, place)),
			Attempt::Write(file) | Attempt::Delete(file) => (inside(file, place), false),
			_ => return None,
		};
		if next.is_empty() && !migrates {
			return None;
		}
		if plan.is_some_and(|plan| !matches!(plan.state, PlanState::Free | PlanState::Approved)) {
			return Some(Halt::NotApproved);
		}
		let approved = plan.filter(|plan| plan.state == PlanState::Approved);
		let allowed =
			|delicate: &Delicate| approved.is_some_and(|plan| plan.touches.contains(delicate));
		let mut delicate: Vec<Delicate> = next.iter().flat_map(|path| Delicate::of(path)).collect();
		if migrates {
			delicate.push(Delicate::Data);
		}
		if let Some(delicate) = delicate
			.into_iter()
			.find(|delicate| self.touches.contains(delicate) && !allowed(delicate))
		{
			return Some(Halt::Past(Reason::Touches(delicate)));
		}
		let mut all: Vec<&String> = touched.iter().chain(&next).collect();
		all.sort();
		all.dedup();
		// Work always finds a few files more than the plan: half as many are let through.
		let most = approved.map_or(0, |plan| plan.files.len() + plan.files.len().div_ceil(2));
		let grows = next.iter().any(|path| !touched.contains(path));
		(grows && all.len() >= self.files.max(most + 1))
			.then_some(Halt::Past(Reason::Files(all.len())))
	}

	/// What the agent is told at the start of a task.
	pub fn instructions(&self, folder: &Path) -> String {
		let mut when = format!("change {} files or more", self.files);
		for delicate in &self.touches {
			write!(when, ", or touch {}", delicate.in_words()).expect("a string takes it");
		}
		format!(
			r#"Before you change anything, think of every file you will change. If you will {when}, hand in a plan first: write {file} and end your turn without changing anything else. The person approves it or asks for changes. For anything smaller, go ahead without a plan.

{{"parts": [{{"what": "...", "detail": "..."}}], "leaves": "...", "proof": "...", "files": ["src/..."], "touches": []}}

- Write for someone who does not read code, in the language of the person: say what will be different, not how.
- parts: 1 to 7. what is a few words; detail is one short sentence.
- leaves: what stays as it is.
- proof: how you will check that it works.
- files: each file you will create, change or delete, from the project's folder.
- touches: any of "data", "sign_in" and "payments".
- While you work, write it again with "done": true in the parts that are finished.

If you find that you need more than the plan says, stop and hand in a new one."#,
			file = folder.join(Plan::FILE).display(),
		)
	}
}

impl Halt {
	/// What the agent is told when it is stopped.
	pub fn for_agent(self, folder: &Path) -> String {
		let file = folder.join(Plan::FILE);
		let file = file.display();
		match self {
			Self::NotApproved => {
				"The person has not approved the plan yet. End your turn without changing anything."
					.into()
			}
			Self::Past(Reason::Files(count)) => format!(
				"This would make {count} changed files, more than what goes ahead without a plan or than the \
				 approved one says. Write a plan with everything you will change in {file} and end your turn."
			),
			Self::Past(Reason::Touches(delicate)) => format!(
				"This touches {}, and no approved plan says so. Write a plan with everything you will change in \
				 {file} and end your turn.",
				delicate.in_words()
			),
		}
	}
}

fn inside(file: &str, place: &Place) -> Vec<String> {
	path::join(Some(&place.folder), file)
		.and_then(|file| {
			let file = path::real(&file);
			let inside = file.strip_prefix(path::real(&place.copy)).ok()?;
			Some(inside.to_string_lossy().into_owned())
		})
		.filter(|file| !file.is_empty())
		.into_iter()
		.collect()
}

/// Commands that change what a database holds, by the words that they have in common.
fn migrates(line: &str, place: &Place) -> bool {
	const TOOLS: &[&str] = &[
		"alembic",
		"artisan",
		"atlas",
		"dbmate",
		"diesel",
		"django-admin",
		"drizzle-kit",
		"flyway",
		"goose",
		"knex",
		"liquibase",
		"manage.py",
		"migrate",
		"mikro-orm",
		"mix",
		"prisma",
		"rails",
		"rake",
		"sea-orm-cli",
		"sequelize",
		"sequelize-cli",
		"sqlx",
		"typeorm",
	];
	shell::read(line, &place.folder, &place.home)
		.calls
		.iter()
		.any(|call| {
			let words = behind(&call.words);
			let Some(at) = words.iter().take(2).position(|word| {
				let name = word.text.rsplit('/').next().unwrap_or_default();
				TOOLS.contains(&name)
			}) else {
				return false;
			};
			words[at..].iter().enumerate().any(|(at, word)| {
				let parts = word.text.split([':', '.', '_', '-']);
				(at > 0 && !word.is_option() || word.is("migrate"))
					&& parts.into_iter().any(|part| {
						matches!(
							part,
							"migrate"
								| "migration"
								| "migrations"
								| "upgrade"
								| "downgrade"
								| "rollback"
								| "push"
								| "reset"
								| "drop"
								| "up"
								| "down"
								| "seed"
						)
					})
			})
		})
}

impl Delicate {
	pub const ALL: [Self; 3] = [Self::Data, Self::SignIn, Self::Payments];

	/// What a file of the project is about, by the words of its path. Tests and documents are not
	/// delicate: they change nothing for anyone.
	pub fn of(path: &str) -> Vec<Self> {
		let words = words(path);
		let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
		let end = path.rsplit_once('.').map_or("", |(_, end)| end);
		if Role::of(path) != Role::Code || has(&["docs"]) {
			return Vec::new();
		}
		let mut found = Vec::new();
		let stored = !matches!(end, "json" | "graphql" | "gql" | "xsd" | "proto")
			&& has(&["schema", "schemas", "esquema", "esquemas"]);
		if stored
			|| matches!(end, "sql" | "prisma" | "dbml")
			|| has(&[
				"migration",
				"migrations",
				"migrate",
				"migracion",
				"migraciones",
				"alembic",
				"liquibase",
				"flyway",
			]) {
			found.push(Self::Data);
		}
		if has(&[
			"auth",
			"authn",
			"authz",
			"authentication",
			"authorization",
			"autenticacion",
			"login",
			"logout",
			"logins",
			"signin",
			"signup",
			"session",
			"sessions",
			"sesion",
			"sesiones",
			"password",
			"passwords",
			"contrasena",
			"contrasenas",
			"oauth",
			"oauth2",
			"oidc",
			"sso",
			"saml",
			"jwt",
			"mfa",
			"2fa",
			"totp",
			"passkey",
			"passkeys",
			"webauthn",
		]) || pair(&words, &[("sign", "in"), ("sign", "up"), ("log", "in")])
		{
			found.push(Self::SignIn);
		}
		if has(&[
			"payment",
			"payments",
			"pay",
			"payout",
			"payouts",
			"checkout",
			"billing",
			"invoice",
			"invoices",
			"refund",
			"refunds",
			"subscription",
			"subscriptions",
			"stripe",
			"paypal",
			"adyen",
			"braintree",
			"redsys",
			"bizum",
			"pago",
			"pagos",
			"pagar",
			"cobro",
			"cobros",
			"factura",
			"facturas",
			"facturacion",
			"reembolso",
			"reembolsos",
			"suscripcion",
			"suscripciones",
		]) {
			found.push(Self::Payments);
		}
		found
	}

	fn in_words(self) -> &'static str {
		match self {
			Self::Data => "stored data (migrations, schemas)",
			Self::SignIn => "how people sign in",
			Self::Payments => "payments",
		}
	}
}

fn pair(words: &[String], pairs: &[(&str, &str)]) -> bool {
	words
		.windows(2)
		.any(|two| pairs.iter().any(|(a, b)| two[0] == *a && two[1] == *b))
}

/// The words of a path: `src/SignIn/loginForm.tsx` is src, sign, in, login, form, tsx.
fn words(path: &str) -> Vec<String> {
	let mut words = vec![String::new()];
	let mut before = ' ';
	for letter in path.chars() {
		let letter = match letter {
			'á' | 'Á' => 'a',
			'é' | 'É' => 'e',
			'í' | 'Í' => 'i',
			'ó' | 'Ó' => 'o',
			'ú' | 'Ú' | 'ü' => 'u',
			'ñ' | 'Ñ' => 'n',
			other => other,
		};
		if !letter.is_alphanumeric() || letter.is_uppercase() && before.is_lowercase() {
			words.push(String::new());
		}
		if letter.is_alphanumeric()
			&& let Some(word) = words.last_mut()
		{
			word.extend(letter.to_lowercase());
		}
		before = letter;
	}
	words.retain(|word| !word.is_empty());
	words
}
