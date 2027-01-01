// Runs in every page, in a world that the page can't see or change. What the browser would show in a
// window of its own (the shape of the pointer, the list of a select) is told to Astreo instead.
(() => {
	const WEB = new Set(['http:', 'https:', 'blob:', 'data:', 'about:', 'javascript:']);
	const tell = (kind, what) => astreoTell(JSON.stringify({ kind, ...what }));
	const box = (rect) => ({ x: rect.x, y: rect.y, width: rect.width, height: rect.height });

	// Where this frame starts in the page, while the ones above can be asked.
	const corner = () => {
		let [x, y] = [0, 0];
		try {
			for (let view = window; view !== view.parent; view = view.parent) {
				const frame = view.frameElement;
				if (!frame) return null;
				const rect = frame.getBoundingClientRect();
				x += rect.x + frame.clientLeft;
				y += rect.y + frame.clientTop;
			}
		} catch {
			return null;
		}
		return { x, y };
	};
	const place = (rect) => {
		const from = corner();
		return from && { ...box(rect), x: rect.x + from.x, y: rect.y + from.y };
	};

	// The shape of the pointer.
	const overText = (event, element) => {
		if (getComputedStyle(element).userSelect === 'none') return false;
		const at = document.caretPositionFromPoint?.(event.clientX, event.clientY);
		const node = at?.offsetNode;
		if (node?.nodeType !== Node.TEXT_NODE || !element.contains(node)) return false;
		const range = document.createRange();
		range.selectNodeContents(node);
		return [...range.getClientRects()].some(
			(rect) =>
				event.clientX >= rect.left &&
				event.clientX <= rect.right &&
				event.clientY >= rect.top &&
				event.clientY <= rect.bottom,
		);
	};
	let shape = '';
	addEventListener(
		'mousemove',
		(event) => {
			const element = event.composedPath()[0];
			if (!(element instanceof Element)) return;
			let now = getComputedStyle(element).cursor.split(',').pop().trim();
			if (now === 'auto') now = overText(event, element) ? 'text' : 'default';
			if (now === shape) return;
			shape = now;
			tell('pointer', { shape });
		},
		{ capture: true, passive: true },
	);
	addEventListener('mouseout', (event) => event.relatedTarget || (shape = ''), { passive: true });

	// Where it is written, for input methods.
	const focused = () => {
		let element = document.activeElement;
		while (element?.shadowRoot?.activeElement) element = element.shadowRoot.activeElement;
		return element;
	};
	const TEXTLESS = /^(button|checkbox|color|file|hidden|image|radio|range|reset|submit)$/;
	const writes = (element) =>
		element instanceof HTMLTextAreaElement ||
		(element instanceof HTMLInputElement && !TEXTLESS.test(element.type)) ||
		element?.isContentEditable === true;
	let asked = false;
	const caret = () => {
		if (asked) return;
		asked = true;
		requestAnimationFrame(() => {
			asked = false;
			const element = focused();
			if (!element || element instanceof HTMLIFrameElement) return;
			if (!writes(element)) return tell('caret', { place: null });
			let rect = element.getBoundingClientRect();
			if (element.isContentEditable) {
				const range = getSelection()?.rangeCount ? getSelection().getRangeAt(0) : null;
				const rects = range?.getClientRects();
				if (rects?.length) rect = rects[rects.length - 1];
			}
			tell('caret', { place: place(rect) });
		});
	};
	for (const name of ['focusin', 'focusout', 'input']) addEventListener(name, caret, true);
	document.addEventListener('selectionchange', caret);

	// What is copied.
	const copied = (event) => {
		let text = event.defaultPrevented ? event.clipboardData.getData('text/plain') : '';
		if (!text && !event.defaultPrevented) {
			const element = focused();
			text =
				typeof element?.selectionStart === 'number'
					? element.type === 'password'
						? ''
						: element.value.slice(element.selectionStart, element.selectionEnd)
					: getSelection().toString();
		}
		if (text) tell('copied', { text });
	};
	addEventListener('copy', copied);
	addEventListener('cut', copied);

	// Lists to choose from.
	let list = null;
	const choose = (select, at) => {
		list = select;
		select.focus();
		const options = [...select.options].map((option) => ({
			text: option.label || option.text,
			group: option.parentElement instanceof HTMLOptGroupElement ? option.parentElement.label : null,
			disabled: option.disabled || option.parentElement.disabled === true || option.hidden,
		}));
		const rect = select.getBoundingClientRect();
		const here = place(rect);
		tell('list', {
			place: here ?? box(rect),
			own: !here,
			at,
			options,
			chosen: select.selectedIndex,
		});
	};
	const listOf = (event) => {
		const element = event.composedPath()[0];
		const select = element instanceof Element ? element.closest('select') : null;
		return select && !select.multiple && select.size < 2 && !select.disabled ? select : null;
	};
	addEventListener('mousedown', (event) => {
		const select = listOf(event);
		if (!select || event.defaultPrevented || event.button !== 0) return;
		event.preventDefault();
		choose(select, { x: event.clientX, y: event.clientY });
	});
	addEventListener('keydown', (event) => {
		const select = listOf(event);
		if (!select || event.defaultPrevented) return;
		const opens = [' ', 'Enter', 'F4'].includes(event.key) || /^Arrow(Up|Down)$/.test(event.key);
		if (!opens) return;
		event.preventDefault();
		choose(select, null);
	});

	// A colour is chosen in a window that nobody would see.
	let color = null;
	addEventListener('click', (event) => {
		const input = event.composedPath()[0];
		if (!(input instanceof HTMLInputElement) || input.type !== 'color') return;
		if (event.defaultPrevented || input.disabled) return;
		event.preventDefault();
		color = input;
		tell('color', { value: input.value });
	});
	const set = (element, change) => {
		change();
		element.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
		element.dispatchEvent(new Event('change', { bubbles: true }));
	};

	// What isn't the web would open another program of the computer.
	const leaves = (address) => {
		try {
			return !WEB.has(new URL(address, location.href).protocol);
		} catch {
			return false;
		}
	};
	addEventListener('click', (event) => {
		const link = event.composedPath().find((element) => element instanceof HTMLAnchorElement);
		if (link?.href && leaves(link.href)) event.preventDefault();
	});
	globalThis.navigation?.addEventListener('navigate', (event) => {
		if (event.cancelable && leaves(event.destination.url)) event.preventDefault();
	});

	// What the page itself has to be asked for, told by the script that runs in its world.
	addEventListener('ASTREO_EVENT', (event) => {
		const { kind, text } = JSON.parse(event.detail);
		if (kind === 'copied' && text) tell('copied', { text });
		if (kind === 'print') tell('print', {});
	});

	globalThis.astreo = {
		choose(index) {
			if (list?.isConnected && index !== list.selectedIndex) {
				const select = list;
				set(select, () => (select.selectedIndex = index));
			}
			list = null;
		},
		color(value) {
			if (color?.isConnected) {
				const input = color;
				set(input, () => (input.value = value));
			}
			color = null;
		},
		// True when the page took care of it.
		paste(text) {
			const data = new DataTransfer();
			data.setData('text/plain', text);
			const event = new ClipboardEvent('paste', {
				clipboardData: data,
				bubbles: true,
				cancelable: true,
				composed: true,
			});
			return !(focused() ?? document).dispatchEvent(event);
		},
	};
})();
