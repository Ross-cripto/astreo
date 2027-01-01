use std::path::Path;

use super::*;
use crate::limits::{Attempt, Place, tests::Computer};

const BIZUM: &str = r#"{
	"parts": [
		{"what": "Bizum junto a la tarjeta", "detail": "Misma página de pago, con tu banco de ahora"},
		{"what": "Devolver desde el pedido", "detail": "Igual que una tarjeta"}
	],
	"leaves": "Pagos con tarjeta ni pedidos ya hechos",
	"proof": "Con el banco en modo de prueba",
	"files": ["src/checkout/Bizum.tsx", "./src/checkout/bank.ts", "src/orders/refund.ts"]
}"#;

fn read(json: &str, before: Option<&Plan>) -> Result<Plan, BadHandIn> {
	Plan::read(json, before, &PlanRule::default())
}

fn halts(place: &Place, plan: Option<&Plan>, touched: &[String], line: &str) -> Option<Halt> {
	PlanRule::default().halts(plan, touched, place, &Attempt::Run(line.into()))
}

fn files(count: usize) -> Vec<String> {
	(0..count)
		.map(|number| format!("src/part{number}.ts"))
		.collect()
}

#[test]
fn a_plan_that_touches_payments_waits_even_if_nobody_says_it() {
	let plan = read(BIZUM, None).unwrap();
	assert_eq!(plan.state, PlanState::Waiting);
	assert_eq!(plan.touches, [Delicate::Payments]);
	assert_eq!(
		plan.reasons(&PlanRule::default()),
		[Reason::Touches(Delicate::Payments)]
	);
	assert_eq!(plan.files[0], "src/checkout/Bizum.tsx");
}

#[test]
fn a_small_plan_goes_ahead() {
	let small = r#"{"parts": [{"what": "Un botón"}], "files": ["src/Button.tsx"]}"#;
	assert_eq!(read(small, None).unwrap().state, PlanState::Free);
}

#[test]
fn only_what_was_seen_is_approved() {
	let first = read(BIZUM, None).unwrap();
	let mut second = read(&BIZUM.replace("Igual que", "Como"), Some(&first)).unwrap();
	assert_eq!((second.version, second.state), (2, PlanState::Waiting));
	assert_eq!(second.approve(1), Err(Changed));
	assert_eq!(second.state, PlanState::Waiting);
	second.approve(2).unwrap();
	// Ticking a part is not another plan.
	let ticked = BIZUM
		.replace("Igual que", "Como")
		.replace("una tarjeta\"", "una tarjeta\", \"done\": true");
	let third = read(&ticked, Some(&second)).unwrap();
	assert_eq!((third.version, third.state), (2, PlanState::Approved));
	assert!(third.parts[1].done);
}

#[test]
fn a_comment_goes_to_the_agent_and_stays() {
	let mut plan = read(BIZUM, None).unwrap();
	let message = plan.ask_changes(1, Some(1), "Sin devoluciones").unwrap();
	assert!(message.contains("«Devolver desde el pedido»") && message.contains("Sin devoluciones"));
	assert_eq!(plan.state, PlanState::Returned);
	let without = BIZUM.replace(
		r#",
		{"what": "Devolver desde el pedido", "detail": "Igual que una tarjeta"}"#,
		"",
	);
	let next = read(&without, Some(&plan)).unwrap();
	assert_eq!((next.version, next.state), (2, PlanState::Waiting));
	assert_eq!(next.comments[0].text, "Sin devoluciones");
}

#[test]
fn a_plan_with_another_shape_is_not_read() {
	for (from, to) in [
		("\"leaves\"", "\"approved\""),
		("src/orders/refund.ts", "../other/refund.ts"),
		("src/orders/refund.ts", "/etc/passwd"),
		("src/orders/refund.ts", "src/**"),
		("Bizum junto a la tarjeta", " "),
	] {
		assert!(read(&BIZUM.replace(from, to), None).is_err(), "{to}");
	}
}

#[test]
fn small_work_needs_no_plan_and_big_work_stops_at_ten() {
	let computer = Computer::new();
	let place = computer.place();
	assert_eq!(halts(&place, None, &[], "echo x > src/app.ts"), None);
	assert_eq!(halts(&place, None, &files(8), "touch src/new.ts"), None);
	assert_eq!(
		halts(&place, None, &files(9), "touch src/new.ts"),
		Some(Halt::Past(Reason::Files(10)))
	);
	// Going back over what is already changed is free, and so is looking.
	assert_eq!(
		halts(&place, None, &files(12), "echo x > src/part1.ts"),
		None
	);
	assert_eq!(halts(&place, None, &files(12), "npm test"), None);
	assert_eq!(
		halts(&place, None, &files(12), "echo x > ../project/a"),
		None
	);
}

#[test]
fn what_is_delicate_stops_at_the_first_file() {
	let computer = Computer::new();
	let place = computer.place();
	let delicate = |delicate| Some(Halt::Past(Reason::Touches(delicate)));
	for (line, expected) in [
		("touch db/migrations/004_add.sql", delicate(Delicate::Data)),
		("npx prisma migrate dev", delicate(Delicate::Data)),
		("bin/rails db:migrate", delicate(Delicate::Data)),
		("python3 manage.py migrate", delicate(Delicate::Data)),
		("uv run alembic upgrade head", delicate(Delicate::Data)),
		("rm src/auth/session.ts", delicate(Delicate::SignIn)),
		("touch src/checkout/Card.tsx", delicate(Delicate::Payments)),
		("npx prisma generate", None),
		("git log -- db/migrations", None),
		("touch src/checkout/Card.test.tsx", None),
	] {
		assert_eq!(halts(&place, None, &[], line), expected, "{line}");
	}
}

#[test]
fn an_approved_plan_lets_through_what_it_says() {
	let computer = Computer::new();
	let place = computer.place();
	let mut plan = read(BIZUM, None).unwrap();
	let line = "touch src/checkout/Bizum.tsx";
	assert_eq!(
		halts(&place, Some(&plan), &[], line),
		Some(Halt::NotApproved)
	);
	assert_eq!(
		halts(&place, Some(&plan), &[], "touch src/other.ts"),
		Some(Halt::NotApproved)
	);
	plan.approve(1).unwrap();
	assert_eq!(halts(&place, Some(&plan), &[], line), None);
	assert_eq!(
		halts(&place, Some(&plan), &[], "touch src/login.ts"),
		Some(Halt::Past(Reason::Touches(Delicate::SignIn)))
	);
	plan.files = files(20);
	assert_eq!(
		halts(&place, Some(&plan), &files(29), "touch src/new.ts"),
		None
	);
	assert_eq!(
		halts(&place, Some(&plan), &files(30), "touch src/new.ts"),
		Some(Halt::Past(Reason::Files(31)))
	);
}

#[test]
fn the_words_of_a_path_say_what_it_touches() {
	use Delicate::{Data, Payments, SignIn};
	for (path, expected) in [
		("src/SignIn/Form.tsx", vec![SignIn]),
		("app/models/session.rb", vec![SignIn]),
		("prisma/schema.prisma", vec![Data]),
		("src/pagos/devolución.ts", vec![Payments]),
		("src/auth/migrations/1.sql", vec![Data, SignIn]),
		("src/author/Author.tsx", vec![]),
		("src/display/Payload.ts", vec![]),
		("package.schema.json", vec![]),
		("docs/payments.md", vec![]),
		("tests/login.py", vec![]),
	] {
		assert_eq!(Delicate::of(path), expected, "{path}");
	}
}

#[test]
fn the_agent_knows_where_to_write_it() {
	let text = PlanRule::default().instructions(Path::new("/private/7"));
	assert!(
		text.contains("/private/7/plan.json") && text.contains("change 10 files or more, or touch")
	);
}
