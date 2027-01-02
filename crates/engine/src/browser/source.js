// Where the code of what is at a place is, if the framework of the page notes it. In the world of the
// page, which is where they note it, so what comes back can be anything.
(x, y) => {
	let element = document.elementFromPoint(x, y);
	while (element?.shadowRoot?.elementFromPoint(x, y)) {
		const inner = element.shadowRoot.elementFromPoint(x, y);
		if (inner === element) break;
		element = inner;
	}
	const named = (type) => type?.displayName || type?.name || type?.render?.name || null;
	for (let one = element; one; one = one.parentElement) {
		const marked = one.closest('[data-astro-source-file]');
		if (marked === one) {
			const line = parseInt(one.getAttribute('data-astro-source-loc'));
			return { file: one.getAttribute('data-astro-source-file'), line };
		}
		const svelte = one.__svelte_meta?.loc;
		if (svelte) return { file: svelte.file, line: svelte.line + 1 };
		const vue = one.__vueParentComponent?.type;
		if (vue?.__file) return { file: vue.__file, component: vue.__name ?? vue.name };
		const key = Object.keys(one).find((name) => name.startsWith('__reactFiber$'));
		if (key) {
			let fiber = one[key];
			let owner = fiber._debugOwner;
			while (owner && !named(owner.type)) owner = owner._debugOwner;
			const component = named(owner?.type);
			if (fiber._debugSource) {
				return { file: fiber._debugSource.fileName, line: fiber._debugSource.lineNumber, component };
			}
			// Since React 19 there is only where it was called from, in the code that was sent. The line
			// there is not the one of the file.
			const calls = String(fiber._debugStack?.stack ?? '').split('\n');
			const call = calls.find((call) => /\/\/[^/]+\//.test(call) && !/node_modules|\/@|react/.test(call));
			const file = call?.match(/https?:\/\/[^/]+(\/[^?:)]+)/)?.[1];
			if (file || component) return { file, component, served: true };
		}
	}
	const component = globalThis.ng?.getOwningComponent?.(element)?.constructor?.name;
	return component ? { component } : null;
}
