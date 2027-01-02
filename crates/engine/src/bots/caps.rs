//! What the bots spend, and how they keep to what the person lets be spent of each account. A bot has
//! no cap of its own: those of a task are of what it writes.

use std::time::SystemTime;

use super::{Helping, Snag};
use crate::{Agent, BotId, Cap, ProjectId, Spender, agent::Quota, engine::State};

impl State {
	/// Why no bot can think with this agent now.
	pub(crate) fn stopped_account(&self, agent: Agent, now: SystemTime) -> Option<Snag> {
		match self.accounts.stop(agent, &self.settings.caps, now)? {
			Cap::Account { renews_at, used_up } => Some(Snag::NoQuota {
				agent,
				renews_at,
				used_up,
			}),
			Cap::Tokens { .. } | Cap::Failures { .. } => None,
		}
	}

	pub(super) fn bot_spent(
		&mut self,
		bot: BotId,
		agent: Agent,
		tokens: u64,
		quota: Option<Quota>,
	) {
		if self.data.world.bot(bot).is_some() {
			self.spend(Spender::Bot(bot), agent, tokens);
		}
		if let Some(quota) = quota {
			self.hear_quota(agent, quota);
		}
	}

	/// Stops the bots of the accounts that got to their stop, and goes on with what they left when
	/// those renew or have more room.
	pub(crate) fn keep_bots_to_accounts(&mut self, now: SystemTime) {
		let turns = self.bots.turns.iter();
		let working: Vec<(BotId, Agent)> = turns
			.filter_map(|(bot, turn)| Some((*bot, turn.agent?)))
			.collect();
		for (bot, agent) in working {
			if let Some(why) = self.stopped_account(agent, now) {
				// Before its turn ends, because the next one can begin there.
				if let Some(mind) = self.bots.mind() {
					mind.stop(bot);
				}
				self.fail_turn(bot, why, String::new(), now);
			}
		}
		let harnesses = self.bots.in_harness.iter();
		let working: Vec<(ProjectId, Agent)> = harnesses
			.filter_map(|(project, harness)| Some((*project, harness.working_agent()?)))
			.collect();
		for (project, agent) in working {
			if let Some(why) = self.stopped_account(agent, now) {
				if let Some(mind) = self.bots.mind() {
					mind.stop_in_harness(project);
				}
				let detail = String::new();
				self.end_in_harness(project, Helping::Stuck { why, detail });
			}
		}
		if self.settings.caps.goes_on {
			let stopped = [Agent::Claude, Agent::Codex]
				.map(|agent| (agent, self.stopped_account(agent, now).is_some()));
			self.retry_failed(|why| match why {
				Snag::NoQuota {
					agent,
					renews_at,
					used_up,
				} => {
					!stopped.contains(&(*agent, true))
						&& (!used_up || renews_at.is_some_and(|at| at <= now))
				}
				_ => false,
			});
		}
	}
}
