// Runs in the world of the page, before anything of it.
(() => {
	// It reaches other computers without the proxy. The browser is told not to, and this is the
	// second lock.
	for (const name of Object.getOwnPropertyNames(globalThis)) {
		if (/^(webkit)?RTC/.test(name)) delete globalThis[name];
	}
	const say = (kind, text) =>
		dispatchEvent(new CustomEvent('ASTREO_EVENT', { detail: JSON.stringify({ kind, text }) }));
	globalThis.print = () => say('print');
	const clipboard = globalThis.Clipboard?.prototype;
	if (clipboard?.writeText) {
		// The clipboard of a browser without a window is its own. The one of the person is written by
		// Astreo, and only just after they clicked or pressed a key.
		clipboard.writeText = async function (text) {
			say('copied', String(text));
		};
	}
})();
