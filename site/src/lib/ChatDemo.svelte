<script lang="ts">
	import { onMount } from 'svelte';
	import { track } from '#lib/track.js';

	type Line = { id: number; name: string; color: string; text: string; mention?: boolean };

	const people = [
		['NightOwl', 0],
		['pixel_pia', 1],
		['MrBiscuit', 2],
		['sannaplays', 3],
		['TurboToast', 4],
		['quietfox', 5],
		['Lagspike', 6],
		['ByteBard', 0],
		['GrumpyCat99', 1],
		['ZeroPing', 2]
	] as const;
	const said = [
		'that was close',
		'anyone know the song name?',
		'GG well played everyone',
		'first time here, love the stream',
		'no way he survives that one',
		'chat is this real',
		'wow, he actually did it',
		"oh no, he doesn't know",
		'åh vad roligt, hej från Sverige',
		'one more run, please',
		"let's go, let's go, this is the last round!",
		'who let him cook'
	];
	// The app's own themes, from crates/app/src/theme.rs. Names keep their hue in each.
	const themes = {
		Dark: ['#14161a', '#1a1d22', '#2b3038', '#e4e7ec', '#8b93a1', '#5ed1b2', '#e8b24c'],
		Midnight: ['#000000', '#0a0b0d', '#20232a', '#dfe3ea', '#7e8694', '#6fb1ff', '#e8b24c'],
		Dusk: ['#1d1a21', '#25212b', '#3b3545', '#ece6ee', '#9c92a6', '#f0a35e', '#e6c15c'],
		Light: ['#fbfbfc', '#f1f2f4', '#d7dae0', '#1c1f24', '#646b78', '#0c8468', '#9a6500']
	};
	const hues = [
		['#ff8a5c', '#b3400e'],
		['#5ed1b2', '#0c7a61'],
		['#e8b24c', '#8a5a00'],
		['#e070d8', '#a02a98'],
		['#7fb4bd', '#2f6b76'],
		['#ff7a7a', '#bd2f2f'],
		['#7c9cff', '#3557c9']
	];
	// How many of these fit depends on the screen; see the styles.
	const channels = ['ann', 'bob', 'cleo', 'dag', 'elsa', 'finn'];
	const KEEP = 32;

	let next = 0;
	function line(): Line {
		// Spread out, but the same on the server and in the browser.
		const [name, hue] = people[(next * 7 + Math.floor(next / 10)) % people.length];
		return {
			id: next,
			name,
			color: `var(--hue-${hue})`,
			text: said[(next++ * 5 + 3) % said.length]
		};
	}

	let logs: Line[][] = $state.raw(channels.map(() => Array.from({ length: 18 }, line)));
	// The height of the lines that are gone from the top of each chat.
	let gone: number[] = $state.raw(channels.map(() => 0));
	let live = $state(false);
	let theme = $state<keyof typeof themes>('Dark');
	let rate = $state(4);
	let playing = $state(false);
	let onScreen = $state(false);
	let shown = $state(3);
	let draft = $state('');
	let box: HTMLElement;

	const look = $derived.by(() => {
		const names = ['back', 'surface', 'line', 'text', 'dim', 'accent', 'warn'];
		const colors = themes[theme].map((c, i) => `--${names[i]}:${c}`);
		return [...colors, ...hues.map((h, i) => `--hue-${i}:${h[theme === 'Light' ? 1 : 0]}`)].join(
			';'
		);
	});

	// Browsers count lines that get pushed up as the page jumping around, but not scrolling.
	// So the chats scroll, and lines that go away leave an empty space of the same height.
	function add(fresh: Line[][]) {
		const lists = box.querySelectorAll('ul');
		gone = gone.map((space, i) => {
			const lines = lists[i].children;
			const extra = Math.min(logs[i].length + fresh[i].length - KEEP, lines.length);
			if (extra <= 0) return space;
			const top = lines[0].getBoundingClientRect().top;
			const height = lines[extra - 1].getBoundingClientRect().bottom - top;
			// Browsers have a limit for how tall something can be, so start over long before it.
			return space > 1e7 ? 0 : space + height;
		});
		logs = logs.map((log, i) => (fresh[i].length ? [...log, ...fresh[i]].slice(-KEEP) : log));
	}

	function toNewest() {
		for (const log of box.querySelectorAll('.log')) log.scrollTop = log.scrollHeight;
	}

	$effect(() => {
		if (live && logs) toNewest();
	});

	onMount(() => {
		live = true;
		playing = !matchMedia('(prefers-reduced-motion: reduce)').matches;
		const watcher = new IntersectionObserver(([entry]) => (onScreen = entry.isIntersecting));
		watcher.observe(box);
		const sizes = new ResizeObserver(() => {
			const all = [...box.querySelectorAll('section')];
			shown = all.filter((chat) => chat.offsetWidth > 0).length;
			if (live) toNewest();
		});
		sizes.observe(box);
		return () => {
			watcher.disconnect();
			sizes.disconnect();
		};
	});

	$effect(() => {
		if (!playing || !onScreen) return;
		let owed = 0;
		let last = performance.now();
		let frame = requestAnimationFrame(function step(now) {
			// Coming back to the tab must not drop a minute of chat at once.
			owed += (Math.min(now - last, 250) / 1000) * rate;
			last = now;
			if (owed >= 1) {
				const fresh: Line[][] = channels.map(() => []);
				for (; owed >= 1; owed--) fresh[Math.floor(Math.random() * shown)].push(line());
				add(fresh);
			}
			frame = requestAnimationFrame(step);
		});
		return () => cancelAnimationFrame(frame);
	});

	const CALM = 4;
	const BUSY = 200;
	function hurry() {
		rate = rate === BUSY ? CALM : BUSY;
		track('demo-speed', { rate });
		// Start a paused chat too, but not for someone who wants things to stay still.
		if (!matchMedia('(prefers-reduced-motion: reduce)').matches) playing = true;
	}

	/** Adds a line to the first chat, the one with a box to write in. */
	function say(message: Line) {
		add(channels.map((_, i) => (i === 0 ? [message] : [])));
	}

	function send(event: SubmitEvent) {
		event.preventDefault();
		const text = draft.trim();
		if (!text) return;
		draft = '';
		track('demo-message');
		say({ id: next++, name: 'you', color: 'var(--accent)', text });
		setTimeout(() => {
			if (box) say({ ...line(), text: '@you haha, true', mention: true });
		}, 900);
	}
</script>

<!-- Keeps the made-up chat out of the text search engines show for the page. -->
<div class="demo" data-nosnippet bind:this={box}>
	<div class="window" style={look}>
		<div class="chats">
			{#each channels as channel, i (channel)}
				<section aria-label="Example chat {channel}">
					<p class="name">{channel}</p>
					<div class={['log', { live }]}>
						<ul style:padding-top="calc(0.4rem + {gone[i]}px)">
							{#each logs[i] as line (line.id)}
								<li class={{ mention: line.mention }}>
									<b style:color={line.color}>{line.name}:</b>
									{line.text}
								</li>
							{/each}
						</ul>
					</div>
					{#if i === 0}
						<form onsubmit={send}>
							<input
								bind:value={draft}
								maxlength="120"
								autocomplete="off"
								aria-label="Write in the example chat"
								placeholder="Write in ann, nobody else sees it"
							/>
						</form>
					{:else}
						<div class="blank" aria-hidden="true">Write in {channel}</div>
					{/if}
				</section>
			{/each}
		</div>
	</div>

	<div class="controls">
		<button type="button" class="pill play" onclick={() => (playing = !playing)}>
			{playing ? 'Pause' : 'Play'}
		</button>
		<button type="button" class="pill" onclick={hurry}>
			{rate === BUSY ? `Back to ${CALM}/s` : `Try ${BUSY}/s`}
		</button>
		<label class="rate">
			<span><output>{rate}</output> {rate === 1 ? 'message' : 'messages'} a second</span>
			<input
				type="range"
				min="1"
				max="200"
				bind:value={rate}
				onchange={() => track('demo-speed', { rate })}
			/>
		</label>
		<fieldset>
			<legend>Theme</legend>
			{#each Object.keys(themes) as name (name)}
				<label>
					<input
						type="radio"
						name="theme"
						value={name}
						bind:group={theme}
						onchange={() => track('demo-theme', { theme: name })}
					/>{name}
				</label>
			{/each}
		</fieldset>
	</div>
</div>

<style>
	.window {
		overflow: hidden;
		border-radius: 0.9rem;
		background: var(--back);
		color: var(--text);
		box-shadow: 0 1.5rem 3rem -1rem rgb(10 60 48 / 0.45);
		font:
			400 0.86rem/1.5 'Segoe UI',
			system-ui,
			sans-serif;
	}
	.chats {
		display: grid;
		grid-auto-columns: 1fr;
		grid-auto-flow: column;
		height: clamp(20rem, 52vh, 30rem);
	}
	section {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
	}
	section + section {
		border-left: 1px solid var(--line);
	}
	section:nth-child(n + 4) {
		display: none;
	}
	.name {
		padding: 0.6rem 0.9rem;
		border-bottom: 1px solid var(--line);
		font-size: 0.9rem;
		font-weight: 600;
	}
	.log {
		position: relative;
		flex: 1;
		overflow: hidden;
	}
	ul {
		position: absolute;
		inset: auto 0 0;
		margin: 0;
		padding: 0.4rem 0;
		list-style: none;
	}
	.live {
		overflow-anchor: none;
	}
	.live ul {
		position: static;
	}
	li {
		padding: 0.12rem 0.9rem;
		overflow-wrap: anywhere;
	}
	.mention {
		background: color-mix(in srgb, var(--warn) 18%, transparent);
		box-shadow: inset 3px 0 var(--warn);
	}
	form,
	.blank {
		margin: 0.5rem;
	}
	form input,
	.blank {
		width: 100%;
		padding: 0.4rem 0.6rem;
		border: 1px solid var(--line);
		border-radius: 0.35rem;
		background: var(--surface);
		color: var(--text);
		font: inherit;
	}
	.blank {
		width: auto;
	}
	.blank,
	form input::placeholder {
		color: var(--dim);
		opacity: 1;
	}
	form input:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 0;
	}

	.controls {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 1rem 2rem;
		margin-top: 1.4rem;
	}
	.play {
		min-width: 5.5rem;
	}
	.pill {
		padding: 0.5rem 1rem;
		border: 2px solid var(--ink);
		border-radius: 2rem;
		background: none;
		color: inherit;
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}
	.pill:hover {
		background: var(--ink);
		color: var(--mint);
	}
	.rate {
		display: flex;
		flex: 1 1 20rem;
		align-items: center;
		gap: 1rem;
	}
	.rate span {
		min-width: 12.5rem;
	}
	output {
		font-weight: 700;
		font-variant-numeric: tabular-nums;
	}
	input[type='range'] {
		flex: 1;
		min-width: 0;
		height: 2rem;
		accent-color: var(--ink);
	}
	fieldset {
		display: flex;
		flex-wrap: wrap;
		gap: 0.3rem 1rem;
		margin: 0;
		padding: 0;
		border: 0;
	}
	legend {
		float: left;
		margin-right: 0.4rem;
		padding: 0.25rem 0;
		font-weight: 600;
	}
	fieldset label {
		display: flex;
		align-items: center;
		gap: 0.35rem;
		padding: 0.25rem 0;
		cursor: pointer;
	}
	input[type='radio'] {
		width: 1.1rem;
		height: 1.1rem;
		margin: 0;
		accent-color: var(--ink);
	}

	/* A wide screen has room for more chats, so the window grows past the text. */
	@media (min-width: 125rem) {
		.window {
			--grow: calc((min(100vw - 8rem, 190rem) - 100%) / 2);
			margin-inline: calc(-1 * var(--grow));
		}
		section:nth-child(4) {
			display: flex;
		}
	}
	@media (min-width: 160rem) {
		section:nth-child(5) {
			display: flex;
		}
	}
	@media (min-width: 200rem) {
		section:nth-child(6) {
			display: flex;
		}
	}
	@media (max-width: 56rem) {
		section:nth-child(3) {
			display: none;
		}
	}
	@media (max-width: 36rem) {
		section:nth-child(2) {
			display: none;
		}
		.rate {
			flex-wrap: wrap;
			gap: 0 1rem;
		}
		input[type='range'] {
			flex-basis: 100%;
		}
	}
</style>
