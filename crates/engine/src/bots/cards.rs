//! What bots do on their own, for the fourth column of the board.

use crate::{
	board::{BotTask, LastRun},
	engine::State,
};

impl State {
	/// The jobs that have a next time, the soonest first.
	pub(crate) fn jobs_of_bots(&self) -> Vec<BotTask> {
		let mut tasks: Vec<_> = self
			.data
			.world
			.bots
			.iter()
			.flat_map(|bot| {
				let jobs = self.inside(bot.id);
				let tasks = jobs.jobs.iter().filter(|job| job.on).filter_map(|job| {
					Some(BotTask {
						bot: bot.id,
						project: None,
						title: job.name.clone(),
						at: job.next?,
						note: String::new(),
						job: Some(LastRun {
							when: job.when,
							tells: job.tells.clone(),
							good: job.runs.first().map(|run| run.good),
						}),
					})
				});
				tasks.collect::<Vec<_>>()
			})
			.collect();
		tasks.sort_by_key(|task| (task.at, task.bot.0));
		tasks
	}
}
