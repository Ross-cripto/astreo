//! What a bot is not to do: what the person takes back from it, what is not its thing, what it was let
//! do only for something, and when it rests.

use std::time::SystemTime;

use super::{
	act::{Hands, NO_PERSON},
	inputs::{Anywhere, DoLess, HoldIn, Lets, NotMine, PauseBot, What},
	look::{bot, short},
};
use crate::bots::{Ability, Deed, Heard, Hold, Leave, MOST_NEVER, Power, Voice, Why};

const CLOSING: &str = "Astreo is closing.";

/// Without an answer, it was.
pub(super) fn was_taken(voice: &Voice, power: &Power, since: SystemTime) -> bool {
	let power = power.clone();
	let taken = voice.look(move |state, bot| state.was_taken(bot, &power, since));
	taken.unwrap_or(true)
}

pub(super) fn only_for(hands: &Hands, power: &Power) -> Option<String> {
	let power = power.clone();
	let only =
		move |state: &crate::engine::State, bot| state.only_for(bot, &power, SystemTime::now());
	hands.voice.look(only).flatten()
}

/// The reason of what it was let do only for something. Nobody but the person can tell whether it is
/// for that, so without one it is not done.
pub(super) fn because(hands: &Hands, power: &Power, why: Option<&str>) -> Result<String, String> {
	let Some(only) = only_for(hands, power) else {
		return Ok(String::new());
	};
	let why = short(why.unwrap_or_default(), 140);
	if why.is_empty() {
		return Err(format!(
			"The person let you do this for something only: «{only}». Use it again and say in `why` how this is \
			 for that, which they see. If it is for something else, ask them first with `ask` and its `lets`."
		));
	}
	Ok(why)
}

pub(super) fn say_why(hands: &Hands, why: String) {
	if !why.is_empty() {
		hands.voice.tell(Heard::Because(why));
	}
}

pub(super) fn is_its_thing(hands: &Hands, power: &Power) -> Result<(), String> {
	let power = power.clone();
	let denied = hands
		.voice
		.look(move |state, bot| state.is_denied(bot, &power));
	match denied {
		Some(false) => Ok(()),
		Some(true) => Err(
			"The person said that it is not your thing, so you can't ask for it. Only they change that, in your \
			 profile."
				.into(),
		),
		None => Err(CLOSING.into()),
	}
}

fn anywhere(hands: &Hands, all: &Anywhere) -> Result<Power, String> {
	let deed = match all.what {
		What::Read => Deed::Read,
		What::Run => Deed::Run,
		What::OpenTasks => Deed::OpenTasks,
		What::Browse => Deed::Browse,
	};
	// One that it got wrong is not all of them.
	match (all.what, &all.project, &all.site) {
		(What::Browse, Some(_), None) => Err("Say which `site`, and not which project.".into()),
		(What::Browse, _, None) | (_, None, None) => Ok(Power::Everywhere { deed }),
		(_, None, Some(_)) if all.what != What::Browse => Err("Say which `project`.".into()),
		_ => hands.power(&Lets {
			what: all.what,
			project: all.project.clone(),
			site: all.site.clone(),
		}),
	}
}

pub(super) fn do_less(hands: &Hands, asked: DoLess) -> Result<String, String> {
	if hands.why != Why::Person {
		return Err(NO_PERSON.into());
	}
	if asked.what.is_empty() {
		return Err("Say what you stop doing.".into());
	}
	let powers = asked.what.iter().map(|all| anywhere(hands, all));
	let powers = powers.collect::<Result<Vec<_>, _>>()?;
	let hold = match asked.from_now_on {
		HoldIn::Ask => Hold::Ask,
		HoldIn::Never => Hold::Never,
	};
	let less = hands.voice.ask(move |state, bot| {
		let now = SystemTime::now();
		let mut less = false;
		for power in &powers {
			less |= state.take_back(bot, power, hold, now);
		}
		less
	});
	match less.ok_or(CLOSING)? {
		true => Ok(
			"It holds from now, and the person sees it in your profile. Do not ask for it again."
				.into(),
		),
		false => Ok("It was like that already: you could do no more than that.".into()),
	}
}

pub(super) fn not_mine(hands: &Hands, never: &[NotMine]) -> Result<Vec<Ability>, String> {
	if never.len() > MOST_NEVER {
		return Err(format!(
			"Say {MOST_NEVER} things at most that are not its thing, the ones that matter."
		));
	}
	let never = never.iter().map(|it| {
		let text = short(&it.text, 60);
		if text.is_empty() {
			return Err("Say in `text` what it is.".into());
		}
		let power = it.is.as_ref().map(|all| anywhere(hands, all)).transpose()?;
		Ok(Ability::new(text, power, Leave::Never))
	});
	never.collect()
}

pub(super) fn pause(hands: &Hands) -> Result<String, String> {
	if hands.why != Why::Person {
		return Err(NO_PERSON.into());
	}
	let paused = hands.voice.ask(|state, bot| state.rest_bot(bot));
	paused.ok_or(CLOSING)?;
	Ok(
		"You rest when this turn ends, until they wake you or write to you. Say it in a few words."
			.into(),
	)
}

pub(super) fn pause_bot(hands: &Hands, asked: PauseBot) -> Result<String, String> {
	if !hands.kind.helper {
		return Err("Only the one that comes with Astreo does that.".into());
	}
	if hands.why != Why::Person {
		return Err(NO_PERSON.into());
	}
	let changed = hands.voice.ask(move |state, me| {
		let other = bot(&state.data.world.bots, &asked.bot).map(|bot| bot.id)?;
		match asked.paused {
			true if other == me => state.rest_bot(me),
			true => state.pause_bot(other),
			false => state.wake_bot(other, SystemTime::now()),
		}
		Ok::<_, &str>(())
	});
	changed.ok_or(CLOSING)??;
	Ok(match asked.paused {
		true => "Paused. It does none of its tasks until the person wakes it or writes to it.",
		false => "Awake. Its tasks go on with their next time.",
	}
	.into())
}
