//! What several parts of the window say about a project.

use std::{ffi::OsStr, path::Path};

use astreo_engine::{Project, World};

/// What tells a project from the others with its name: the nearest folder that is not the same.
/// `None` when nobody else is called like it.
pub fn told_apart(world: &World, project: &Project) -> Option<String> {
	let others: Vec<&Path> = world
		.projects
		.iter()
		.filter(|other| other.id != project.id && other.name == project.name)
		.map(|other| &*other.path)
		.collect();
	if others.is_empty() {
		return None;
	}
	let folders = || {
		let names = project.path.ancestors().map(Path::file_name).enumerate();
		names
			.filter_map(|(above, name)| Some((above, name?)))
			// Its own name again would say nothing.
			.filter(|(_, name)| *name != project.name.as_str())
	};
	let differs =
		|(above, name): &(usize, &OsStr), other: &&Path| folder(other, *above) != Some(*name);
	let place = folders()
		.find(|here| others.iter().all(|other| differs(here, other)))
		.or_else(|| folders().find(|here| others.iter().any(|other| differs(here, other))))
		.map_or(project.path.as_os_str(), |(_, name)| name);
	Some(place.to_string_lossy().into_owned())
}

fn folder(path: &Path, above: usize) -> Option<&OsStr> {
	path.ancestors().nth(above)?.file_name()
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;

	use astreo_engine::{Look, Origin, ProjectId};

	use super::*;

	#[test]
	fn same_names_are_told_apart_by_the_first_folder_that_differs() {
		let project = |id, name: &str, path: &str| {
			Arc::new(Project {
				id: ProjectId(id),
				name: name.into(),
				path: path.into(),
				look: Look::ALL[0],
				origin: Origin::Own,
				missing: false,
				git: true,
				tasks: Vec::new(),
			})
		};
		let world = World {
			projects: vec![
				project(1, "web", "/code/acme/web"),
				project(2, "web", "/code/mine/web"),
				project(3, "web", "/code/mine/old-web"),
				project(4, "api", "/code/acme/api"),
				project(5, "twin", "/a/b"),
				project(6, "twin", "/a/b/b"),
			],
			..World::default()
		};
		let places: Vec<_> = world
			.projects
			.iter()
			.map(|project| told_apart(&world, project))
			.collect();
		let places: Vec<_> = places.iter().map(Option::as_deref).collect();
		assert_eq!(
			places,
			[
				Some("acme"),
				Some("mine"),
				Some("old-web"),
				None,
				Some("a"),
				Some("b")
			]
		);
	}
}
