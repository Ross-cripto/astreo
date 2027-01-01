use std::time::SystemTime;

use crate::{
	audit::{Checked, Count, Doubt},
	limits::{Act, Area, Attempt, BranchUse, Deed, Name, Place},
	plan::{Delicate, PlanRule, PlanState, Reason},
};

#[test]
fn the_audit_says_what_is_drawn() {
	let audit = super::audit();
	assert_eq!(
		audit.asked,
		"Descargar cada receta en PDF, con la foto y los pasos numerados"
	);
	assert_eq!(audit.worked.as_secs(), 38 * 60);
	let minutes = |at| SystemTime::now().duration_since(at).unwrap().as_secs() / 60;
	assert_eq!(minutes(audit.at), 2);
	let doubts: Vec<&str> = audit
		.unchecked
		.iter()
		.map(|doubt| match &doubt.doubt {
			Doubt::Said(note) => note.what.as_str(),
			other => panic!("{other:?}"),
		})
		.collect();
	assert_eq!(doubts, ["Recetas sin foto", "Papel A5"]);
	let [Checked::Ran(tests), Checked::Claim { note, opened, .. }] = &audit.checked[..] else {
		panic!("{:?}", audit.checked);
	};
	assert!(matches!(
		tests.check.count,
		Some(Count::Tests {
			passed: 148,
			failed: 0,
			..
		})
	));
	assert_eq!((note.what.as_str(), opened.len()), ("3 recetas en PDF", 3));
	assert_eq!((audit.changed.added, audit.changed.removed), (214, 31));
	assert_eq!(
		(audit.changed.notes.len(), audit.changed.others.len()),
		(3, 3)
	);
	assert_eq!(audit.decided.len(), 2);
	let [limit] = &audit.limits[..] else {
		panic!("{:?}", audit.limits);
	};
	assert_eq!((minutes(limit.at), limit.hit.act), (9, Act::Stop));
	let push = Deed::Branch {
		does: BranchUse::Push,
		name: Some("main".into()),
	};
	assert_eq!(limit.hit.deed, push);
	assert!(!audit.behind);
}

#[test]
fn the_harness_says_what_is_drawn() {
	let harness = super::harness();
	let counts = Area::ALL.map(|area| harness.in_area(area).count());
	assert_eq!(counts, [4, 3, 3, 1, 1, 3]);
	let first: Vec<&Name> = harness
		.first(3)
		.into_iter()
		.map(|guardrail| &guardrail.name)
		.collect();
	let own = |name: &str| Name::Own(name.into());
	assert_eq!(
		first,
		[
			&own("Funciones de menos de 40 líneas"),
			&own("Las recetas guardadas no se tocan"),
			&own("Solo tus colores")
		]
	);
	assert_eq!((harness.rounds, harness.reviewers.len()), (3, 5));
	let copy = std::path::PathBuf::from("/copias/otra");
	let place = Place {
		project: crate::ProjectId(1),
		copy: copy.clone(),
		folder: copy,
		home: "/home/persona".into(),
		writable: Vec::new(),
		branch: Some("otra".into()),
		protected: vec!["main".into()],
	};
	let act = |line: &str| harness.judge(&place, &Attempt::Run(line.into())).act();
	assert_eq!(act("rm datos/recetas/cocido.json"), Some(Act::Stop));
	assert_eq!(act("cat datos/recetas/cocido.json"), None);
}

#[test]
fn the_plan_says_what_is_drawn() {
	let plan = super::plan();
	assert_eq!(plan.parts.len(), 3);
	assert_eq!((plan.files.len(), plan.state), (8, PlanState::Waiting));
	let reasons = plan.reasons(&PlanRule::default());
	assert_eq!(reasons, [Reason::Touches(Delicate::Payments)]);
}
