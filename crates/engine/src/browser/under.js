// What is at a place of the page, for the person to point at it. In our own world.
(x, y) => {
	let [left, top] = [0, 0];
	let element = document.elementFromPoint(x, y);
	for (;;) {
		let inner = element?.shadowRoot?.elementFromPoint(x - left, y - top);
		if (element instanceof HTMLIFrameElement) {
			let page = null;
			try {
				page = element.contentDocument;
			} catch {}
			if (page) {
				const rect = element.getBoundingClientRect();
				left += rect.x + element.clientLeft;
				top += rect.y + element.clientTop;
				inner = page.elementFromPoint(x - left, y - top);
			}
		}
		if (!inner || inner === element) break;
		element = inner;
	}
	if (!element || element === element.ownerDocument.documentElement) return null;
	// The letters of a button or the drawing of an icon are not what a person means.
	const whole = element.closest('button, a, select, summary, label, [role=button], [role=tab], svg');
	if (whole) element = whole.closest('button, a, [role=button]') ?? whole;

	const tag = element.localName;
	const role = element.getAttribute('role') ?? '';
	const typed = tag === 'input' ? element.type : '';
	const KINDS = [
		['button', tag === 'button' || role === 'button' || /^(submit|button|reset)$/.test(typed)],
		['link', tag === 'a' || role === 'link'],
		['field', /^(input|textarea|select)$/.test(tag) || element.isContentEditable],
		['heading', /^h[1-6]$/.test(tag) || role === 'heading'],
		['image', /^(img|svg|picture|canvas|video|figure)$/.test(tag) || role === 'img'],
		['item', tag === 'li' || tag === 'dt' || tag === 'dd' || role === 'listitem'],
		['list', /^(ul|ol|dl)$/.test(tag) || role === 'list'],
		['table', /^(table|thead|tbody|tr|td|th)$/.test(tag)],
		['form', tag === 'form'],
		['text', /^(p|span|strong|em|b|i|small|label|blockquote|code|pre|time)$/.test(tag)],
	];
	const kind = KINDS.find(([, is]) => is)?.[0] ?? 'part';

	const tidy = (text) => (text ?? '').replace(/\s+/g, ' ').trim();
	const labelled = element.getAttribute('aria-labelledby');
	const said = tag === 'select' ? element.selectedOptions[0]?.textContent : element.innerText;
	const name =
		tidy(element.getAttribute('aria-label')) ||
		tidy(labelled && element.getRootNode().getElementById?.(labelled)?.textContent) ||
		tidy(element.getAttribute('alt')) ||
		tidy(element.labels?.[0]?.textContent) ||
		tidy(element.getAttribute('placeholder')) ||
		tidy(tag === 'svg' ? element.querySelector('title')?.textContent : said) ||
		tidy(element.getAttribute('title'));

	const root = element.getRootNode();
	const alone = (selector) => {
		try {
			return root.querySelectorAll(selector).length === 1;
		} catch {
			return false;
		}
	};
	// A name with many digits was made by a program and will be another tomorrow.
	const lasts = (name) => name && !/\d{3,}|^:|[0-9a-f]{8}/.test(name);
	const short = (one) => {
		if (lasts(one.id) && alone(`#${CSS.escape(one.id)}`)) return `#${CSS.escape(one.id)}`;
		for (const mark of ['data-testid', 'data-test', 'name']) {
			const value = one.getAttribute(mark);
			const selector = `${one.localName}[${mark}=${JSON.stringify(value)}]`;
			if (value && alone(selector)) return selector;
		}
		return null;
	};
	const path = [];
	for (let one = element; one && one !== root; one = one.parentElement) {
		const known = short(one);
		if (known) {
			path.unshift(known);
			break;
		}
		const named = [...one.classList].filter(lasts).slice(0, 2);
		let step = one.localName + named.map((name) => `.${CSS.escape(name)}`).join('');
		const same = one.parentElement
			? [...one.parentElement.children].filter((other) => other.matches(step))
			: [];
		if (same.length > 1) {
			const alike = [...one.parentElement.children].filter((c) => c.localName === one.localName);
			step += `:nth-of-type(${alike.indexOf(one) + 1})`;
		}
		path.unshift(step);
		if (alone(path.join(' > '))) break;
	}

	const rect = element.getBoundingClientRect();
	return {
		place: { x: rect.x + left, y: rect.y + top, width: rect.width, height: rect.height },
		radius: parseFloat(getComputedStyle(element).borderTopLeftRadius) || 0,
		kind,
		name: name.slice(0, 300),
		selector: path.join(' > '),
		tag: element.cloneNode(false).outerHTML.slice(0, 600),
	};
}
