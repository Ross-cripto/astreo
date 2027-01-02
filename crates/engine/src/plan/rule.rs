use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Plan, PlanState};
use crate::{
	audit::Role,
	limits::{self, Attempt, Place, path, programs::behind, shell},
	permissions::library,
};

/// When a plan has to be approved before anything is written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRule {
	/// From this many files on. Nothing when any number goes ahead.
	pub files: Option<usize>,
	pub touches: Vec<Delicate>,
}

/// Parts of a project where a mistake is expensive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delicate {
	/// Migrations, schemas and the files of what is stored.
	Data,
	Payments,
	/// How people sign in, what each one can do, and the keys.
	SignIn,
	/// One that the project did not have.
	Library,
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
			files: Some(10),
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
		let (next, mut delicate) = match attempt {
			Attempt::Run(line) => {
				let migrates = migrates(line, place).then_some(Delicate::Data);
				let adds = library::adds(line, place).then_some(Delicate::Library);
				let delicate: Vec<_> = migrates.into_iter().chain(adds).collect();
				(limits::writes(line, place), delicate)
			}
			Attempt::Write(file) | Attempt::Delete(file) => (
				path::from_copy(file, place).into_iter().collect(),
				Vec::new(),
			),
			_ => return None,
		};
		if next.is_empty() && delicate.is_empty() {
			return None;
		}
		if plan.is_some_and(|plan| !matches!(plan.state, PlanState::Free | PlanState::Approved)) {
			return Some(Halt::NotApproved);
		}
		let approved = plan.filter(|plan| plan.state == PlanState::Approved);
		let allowed =
			|delicate: &Delicate| approved.is_some_and(|plan| plan.touches.contains(delicate));
		delicate.extend(next.iter().flat_map(|path| Delicate::of(path)));
		if let Some(delicate) = delicate
			.into_iter()
			.find(|delicate| self.touches.contains(delicate) && !allowed(delicate))
		{
			return Some(Halt::Past(Reason::Touches(delicate)));
		}
		let files = self.files?;
		let mut all: Vec<&String> = touched.iter().chain(&next).collect();
		all.sort();
		all.dedup();
		// Work always finds a few files more than the plan: half as many are let through.
		let most = approved.map_or(0, |plan| plan.files.len() + plan.files.len().div_ceil(2));
		let grows = next.iter().any(|path| !touched.contains(path));
		(grows && all.len() >= files.max(most + 1)).then_some(Halt::Past(Reason::Files(all.len())))
	}

	/// The same when the project already has a library that it did not: nothing goes on with it until
	/// a plan that says so is approved, or the library is taken out.
	pub(crate) fn halts_for_library(&self, plan: Option<&Plan>) -> Option<Halt> {
		let allowed = plan.is_some_and(|plan| {
			plan.state == PlanState::Approved && plan.touches.contains(&Delicate::Library)
		});
		(self.touches.contains(&Delicate::Library) && !allowed)
			.then_some(Halt::Past(Reason::Touches(Delicate::Library)))
	}

	/// What the agent is told at the start of a task.
	pub fn instructions(&self, folder: &Path) -> String {
		let many = self
			.files
			.map(|files| format!("change {files} files or more"));
		let touch = self
			.touches
			.iter()
			.map(|delicate| format!("touch {}", delicate.in_words()));
		let when = many
			.into_iter()
			.chain(touch)
			.collect::<Vec<_>>()
			.join(", or ");
		let file = folder.join(Plan::FILE);
		let file = file.display();
		// The person can change their mind while it works, so it always knows how to write one.
		let first = if when.is_empty() {
			format!(
				"Go ahead without a plan. Only if you are told that one is needed, write it in {file} and end your \
				 turn without changing anything else. The person approves it or asks for changes."
			)
		} else {
			format!(
				"Before you change anything, think of every file you will change. If you will {when}, hand in a plan \
				 first: write {file} and end your turn without changing anything else. The person approves it or asks \
				 for changes. For anything smaller, go ahead without a plan."
			)
		};
		format!(
			r#"{first}

{{"parts": [{{"what": "...", "detail": "..."}}], "leaves": "...", "proof": "...", "files": ["src/..."], "touches": []}}

- Write for someone who does not read code, in the language of the person: say what will be different, not how.
- parts: 1 to 7. what is a few words; detail is one short sentence.
- leaves: what stays as it is.
- proof: how you will check that it works.
- files: each file you will create, change or delete, from the project's folder.
- touches: any of "data", "payments", "sign_in" and "library".
- While you work, write it again with "done": true in the parts that are finished.

If you find that you need more than the plan says, stop and hand in a new one."#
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

/// The file where a program finds its keys, and not the one that says which it needs.
fn is_env(path: &str) -> bool {
	let name = path.rsplit('/').next().unwrap_or_default();
	name.starts_with(".env")
		&& !["example", "sample", "template"]
			.iter()
			.any(|end| name.ends_with(end))
}

/// A database is asked for something that is not only to read it. What nobody can know is that too.
fn writes_data(words: &[shell::Word], reads_file: bool) -> bool {
	const CLIENTS: &[&str] = &[
		"cockroach",
		"duckdb",
		"mariadb",
		"mongo",
		"mongosh",
		"mysql",
		"psql",
		"redis-cli",
		"sqlcmd",
		"sqlite3",
	];
	const WRITES: &[&str] = &[
		"alter",
		"create",
		"delete",
		"deletemany",
		"deleteone",
		"drop",
		"dropdatabase",
		"insert",
		"insertmany",
		"insertone",
		"merge",
		"remove",
		"rename",
		"replace",
		"truncate",
		"update",
		"updatemany",
		"updateone",
	];
	const WRITES_OF_REDIS: &[&str] = &[
		"append", "decr", "del", "expire", "flushall", "flushdb", "getdel", "hdel", "hset", "incr",
		"lpush", "mset", "rpush", "sadd", "set", "setex", "srem", "unlink", "xadd", "zadd", "zrem",
	];
	let Some((program, args)) = words.split_first() else {
		return false;
	};
	let name = program.text.rsplit('/').next().unwrap_or_default();
	if matches!(name, "dropdb" | "createdb" | "pg_restore" | "mongorestore") {
		return true;
	}
	if !CLIENTS.contains(&name) {
		return false;
	}
	reads_file
		|| args.iter().any(|arg| {
			!arg.whole
				|| matches!(arg.text.as_str(), "-f" | "--file" | "--pipe")
				|| arg.text.starts_with("--file=")
				|| arg
					.text
					.to_lowercase()
					.split(|c: char| !c.is_alphanumeric() && c != '_')
					.any(|word| {
						WRITES.contains(&word)
							|| name == "redis-cli" && WRITES_OF_REDIS.contains(&word)
					})
		})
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
			if writes_data(words, !call.reads.is_empty()) {
				return true;
			}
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
	pub const ALL: [Self; 4] = [Self::Data, Self::Payments, Self::SignIn, Self::Library];

	/// What a file of the project is about, by the words of its path. Tests and documents are not
	/// delicate: they change nothing for anyone.
	pub fn of(path: &str) -> Vec<Self> {
		let words = words(path);
		let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
		let end = path.rsplit_once('.').map_or("", |(_, end)| end);
		// What a program keeps in it, whatever its folder is for.
		if matches!(end, "db" | "sqlite" | "sqlite3" | "duckdb") {
			return vec![Self::Data];
		}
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
			"permission",
			"permissions",
			"permiso",
			"permisos",
			"rbac",
			"acl",
			"secret",
			"secrets",
			"secreto",
			"secretos",
			"credential",
			"credentials",
			"credenciales",
			"apikey",
			"apikeys",
		]) || pair(
			&words,
			&[
				("sign", "in"),
				("sign", "up"),
				("log", "in"),
				("api", "key"),
				("api", "keys"),
			],
		) || matches!(end, "pem" | "p12" | "pfx" | "keystore" | "jks")
			|| is_env(path)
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
			Self::SignIn => "how people sign in, what they are allowed to do, or keys",
			Self::Payments => "payments",
			Self::Library => "the libraries of the project by adding a new one",
		}
	}
}

pub(crate) fn pair(words: &[String], pairs: &[(&str, &str)]) -> bool {
	words
		.windows(2)
		.any(|two| pairs.iter().any(|(a, b)| two[0] == *a && two[1] == *b))
}

/// The words of a path: `src/SignIn/loginForm.tsx` is src, sign, in, login, form, tsx.
pub(crate) fn words(path: &str) -> Vec<String> {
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
