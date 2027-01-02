// What a bot sees of the page and where it may put its hands. In our own world.
(() => {
	const WEB = /^https?:$/;
	const tidy = (text) => (text ?? '').replace(/\s+/g, ' ').trim();
	const press = 'button, summary, [role=button], [role=menuitem], [role=tab], [role=option], [role=switch], [role=checkbox], [role=radio], [onclick]';
	const parts = [];

	const named = (one) => {
		const by = one.getAttribute('aria-labelledby');
		return (
			tidy(one.getAttribute('aria-label')) ||
			tidy(by && one.getRootNode().getElementById?.(by)?.textContent) ||
			tidy(one.labels?.[0]?.textContent) ||
			tidy(one.getAttribute('placeholder')) ||
			tidy(one.getAttribute('alt')) ||
			tidy(/^(submit|button|reset)$/.test(one.type) ? one.value : '') ||
			tidy(one.matches('input, textarea, select') ? '' : one.innerText) ||
			tidy(one.getAttribute('title')) ||
			tidy(one.getAttribute('name'))
		);
	};

	// What only the person writes, and nobody else reads.
	const SECRET_FILL = /^(cc-|one-time-code$|.*-password$)/;
	const SECRET_NAME =
		/passw|contrase|\b(pin|otp|cvc|cvv|cvn|csc|iban|ssn)\d?\b|card.?(num|holder|code)|n[uú]mero de (la )?tarjeta|tarjeta|security code|c[oó]digo de (seguridad|verificaci)|verification code|one.?time|caducidad|expir|kreditkarte|carte bancaire|cart[aã]o/i;
	const writes = (one) =>
		one.isContentEditable ||
		(one.matches('input, textarea') &&
			!/^(button|checkbox|color|file|hidden|image|radio|range|reset|submit)$/.test(one.type));
	const secret = (one) => {
		if (!writes(one) && !one.matches('select')) return false;
		if (one.type === 'password') return true;
		const fill = (one.getAttribute('autocomplete') ?? '').toLowerCase().split(/\s+/);
		if (fill.some((word) => SECRET_FILL.test(word))) return true;
		return [named(one), one.id, one.getAttribute('name')].some((name) => SECRET_NAME.test(name ?? ''));
	};
	const asksSecrets = (form) => [...(form?.elements ?? [])].some(secret);

	// Paying, sending and signing in, in the words that a button has for them.
	const THEIRS = new RegExp(
		[
			'pay', 'buy', 'purchase', 'order now', 'place (my |your |the )?order', 'book now', 'donate', 'subscribe',
			'send', 'submit', 'publish', 'post', 'reply', 'share', 'transfer', 'confirm', 'delete', 'remove account',
			'sign ?(in|up)', 'log ?(in|on)', 'register', 'create (an |my )?account', 'continue with', 'authori[sz]e',
			'paga(r|a)?', 'compra(r|a)?', 'reservar?', 'realizar (el )?pedido', 'hacer (el )?pedido', 'donar?', 'suscr[ií]b\\S*',
			'env[ií]ar?', 'publicar?', 'responder?', 'comentar?', 'compartir', 'transferir', 'confirmar?', 'eliminar', 'borrar',
			'inici(ar|a) sesi[oó]n', 'entrar?', 'acceder?', 'reg[ií]str\\S*', 'crear? (una |mi )?cuenta', 'continuar con', 'autorizar?',
			'payer', 'acheter', 'commander', 'envoyer', 'publier', 'se connecter', "s'inscrire", 'r[eé]server',
			'bezahlen', 'kaufen', 'bestellen', '(ab)?senden', 'anmelden', 'einloggen', 'buchen', 'registrieren',
			'acquista', 'invia', 'accedi', 'prenota', 'comprar', 'finalizar (a )?compra',
		]
			.map((word) => `(^|[^\\p{L}])${word}(?![\\p{L}])`)
			.join('|'),
		'iu',
	);
	// Of the page or of the form that it is in, when pressing it sends what the form has.
	const sends = (one) =>
		one.form && (one.matches('button:not([type]), [type=submit], [type=image]') || one.type === 'submit')
			? one.form
			: null;
	const goes = (one) => {
		const link = one.closest('a[href]');
		if (!link || one.closest('[role=button]')) return false;
		try {
			const to = new URL(link.href);
			return WEB.test(to.protocol) && link.getAttribute('href').trim()[0] !== '#';
		} catch {
			return false;
		}
	};
	const formIsTheirs = (form) => form.method === 'post' || form.method === 'dialog' || asksSecrets(form);
	const theirs = (one) => {
		if (secret(one)) return true;
		const form = sends(one);
		if (form && formIsTheirs(form)) return true;
		return !goes(one) && !writes(one) && !one.matches('select') && THEIRS.test(named(one));
	};

	// Where the key that ends the writing only looks for what was written. In any other field that holds
	// several lines or has no form, as those of the chats, that key may send it.
	const FINDS = /search|find|filter|busca|encuentra|filtra|recherche|cherche|such|cerca|procura|pesquis/i;
	const finds = (one) =>
		one.type === 'search' ||
		one.matches('[role=searchbox]') ||
		one.closest('search, [role=search]') !== null ||
		FINDS.test(named(one));
	const mayEnter = (one) =>
		one.form ? !formIsTheirs(one.form) && (one.matches('input') || finds(one)) : finds(one);

	const seen = (one) =>
		one.checkVisibility({ opacityProperty: true, visibilityProperty: true }) &&
		one.getBoundingClientRect().width > 0;
	const open = (frame) => {
		try {
			return frame.contentDocument;
		} catch {
			return null;
		}
	};
	// Where it is in the page on screen, also inside a frame.
	const place = (one) => {
		const rect = one.getBoundingClientRect();
		let [x, y] = [rect.x, rect.y];
		for (let view = one.ownerDocument.defaultView; view?.frameElement && view !== window; view = view.parent) {
			const frame = view.frameElement;
			const outer = frame.getBoundingClientRect();
			x += outer.x + frame.clientLeft;
			y += outer.y + frame.clientTop;
		}
		return { x, y, width: rect.width, height: rect.height };
	};

	const KINDS = [
		['link', (one) => one.matches('a[href]')],
		['list', (one) => one.matches('select')],
		['field', writes],
		['box', (one) => /^(checkbox|radio)$/.test(one.type)],
		['button', (one) => one.matches(press) || /^(submit|button|reset|image)$/.test(one.type)],
	];
	const LONGEST = 24000;
	const MOST = 400;

	const look = () => {
		parts.length = 0;
		const covered = [];
		let text = '';
		let line = '';
		const end = () => {
			if (line.trim()) text += `${tidy(line)}\n`;
			line = '';
		};
		const walk = (node) => {
			if (text.length > LONGEST) return;
			if (node.nodeType === Node.TEXT_NODE) {
				line += node.data;
				return;
			}
			if (!(node.nodeType === Node.ELEMENT_NODE)) {
				for (const child of node.childNodes) walk(child);
				return;
			}
			if (/^(script|style|noscript|template|head)$/.test(node.localName)) return;
			if (node.localName === 'iframe') {
				if (!seen(node)) return;
				const inside = open(node);
				// What a frame of another site says can't be told from here, nor if it has a card in it.
				if (inside) walk(inside);
				else covered.push(place(node));
				return;
			}
			if (getComputedStyle(node).display !== 'contents' && !seen(node)) return;
			const kind = parts.length < MOST && KINDS.find(([, is]) => is(node))?.[0];
			if (kind) {
				const number = parts.push(node);
				const hidden = secret(node);
				if (hidden) covered.push(place(node));
				let told = ` [${number}] ${kind} ${JSON.stringify(named(node).slice(0, 200))}`;
				if (hidden) told += ' (only the person)';
				else if (kind === 'field') told += ` = ${JSON.stringify((node.value ?? node.innerText).slice(0, 400))}`;
				else if (kind === 'list') {
					const options = [...node.options].slice(0, 60).map((option) => tidy(option.label));
					told += ` = ${JSON.stringify(tidy(node.selectedOptions[0]?.label))} of ${JSON.stringify(options)}`;
				} else if (kind === 'box') told += node.checked ? ' (on)' : ' (off)';
				if (!hidden && theirs(node)) told += ' (only the person)';
				if (node.disabled) told += ' (off)';
				line += `${told} `;
				return;
			}
			const block = !/^(inline|contents)/.test(getComputedStyle(node).display);
			if (block) end();
			if (/^h[1-6]$/.test(node.localName)) line += `${'#'.repeat(Number(node.localName[1]))} `;
			if (node.localName === 'img') line += ` ${tidy(node.alt)} `;
			for (const child of (node.shadowRoot ?? node).childNodes) walk(child);
			if (block) end();
		};
		walk(document.body ?? document.documentElement);
		end();
		return { title: tidy(document.title).slice(0, 300), text: text.slice(0, LONGEST), covered };
	};

	// Brings a part to the screen and says where to press it, or why not.
	const reach = (number, sending) => {
		const one = parts[number - 1];
		if (!one?.isConnected || !seen(one) || one.disabled) return { no: 'gone' };
		one.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
		if (theirs(one)) return { no: 'theirs' };
		// A key that ends the writing sends the form, as its button does.
		if (sending && !mayEnter(one)) return { no: 'theirs' };
		const button = sending && [...(one.form?.elements ?? [])].find((other) => sends(other));
		if (button && theirs(button)) return { no: 'theirs' };
		const at = place(one);
		const spot = { x: at.x + at.width / 2, y: at.y + at.height / 2 };
		let top = document.elementFromPoint(spot.x, spot.y);
		for (let from = { x: 0, y: 0 }; top; ) {
			if (top.localName === 'iframe' && open(top)) {
				const outer = top.getBoundingClientRect();
				from = { x: from.x + outer.x + top.clientLeft, y: from.y + outer.y + top.clientTop };
				top = open(top).elementFromPoint(spot.x - from.x, spot.y - from.y);
			} else if (top.shadowRoot && top !== one && !one.contains(top)) {
				const inner = top.shadowRoot.elementFromPoint(spot.x - from.x, spot.y - from.y);
				if (!inner || inner === top) break;
				top = inner;
			} else break;
		}
		const same = top && (one.contains(top) || top.contains(one) || top.closest('label')?.control === one);
		if (!same) return { no: 'covered' };
		// What is inside can be another thing than what holds it.
		const held = top.closest('button, a, input, select, textarea, [role=button]');
		if (held && held !== one && theirs(held)) return { no: 'theirs' };
		return { place: at, radius: parseFloat(getComputedStyle(one).borderTopLeftRadius) || 0, spot };
	};

	// Whether a field of secrets has something in it, wherever the page can be read.
	const typed = (root) =>
		[...root.querySelectorAll('*')].some(
			(one) =>
				(writes(one) && secret(one) && (one.value ?? one.textContent) !== '') ||
				(one.shadowRoot && typed(one.shadowRoot)) ||
				(one.localName === 'iframe' && open(one) && typed(open(one))),
		);

	globalThis.astreoBot = {
		look,
		reach,
		typed: () => typed(document),
		// Empties the field that was just pressed, for what the bot writes.
		clear(number) {
			const one = parts[number - 1];
			if (!one || one.getRootNode().activeElement !== one || secret(one)) return false;
			if (one.isContentEditable) one.ownerDocument.getSelection().selectAllChildren(one);
			else one.select();
			return true;
		},
		choose(number, label) {
			const one = parts[number - 1];
			const option = [...(one?.options ?? [])].find((option) => tidy(option.label) === tidy(label));
			if (!option || option.disabled || secret(one)) return false;
			one.value = option.value;
			option.selected = true;
			one.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
			one.dispatchEvent(new Event('change', { bubbles: true }));
			return true;
		},
	};
})();
