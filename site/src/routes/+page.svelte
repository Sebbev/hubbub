<script lang="ts">
	import ChatDemo from '#lib/ChatDemo.svelte';
	import Seo from '#lib/Seo.svelte';
	import { downloads, iphone, version } from '#lib/site.js';
	import { track } from '#lib/track.js';

	// Name, color, question, answer, and a link after it when there is more to read.
	const asked: [string, string, string, string, [string, string]?][] = [
		[
			'pixel_pia',
			'#c3a6ff',
			'do I need an account?',
			'Not to read. Sign in with Twitch to write, moderate or see who you follow.'
		],
		[
			'MrBiscuit',
			'#e8b24c',
			'can I watch the stream in it too',
			'Yes, if you want to. It plays beside your chats, with the chat on the left or the right, or in a window of its own on Windows. On Linux it always has its own window. Sign in to the player and your Turbo and subs count.'
		],
		[
			'sannaplays',
			'#e070d8',
			'does it have 7TV',
			"Yes, and BetterTTV, FrankerFaceZ and Twitch's own. FrankerFaceZ's effects work too, like ffzW for a wide one. The emote menu has a tab for each, with your sub emotes sorted by channel. Or type : and two letters and it suggests some."
		],
		[
			'quietfox',
			'#ff7a7a',
			"how do I know who's live?",
			'There is a list of everyone you follow who is live, with a picture of each stream.'
		],
		[
			'GrumpyCat99',
			'#ff8a5c',
			'can I copy what someone said?',
			'Yes. Drag over one message or several and press Ctrl+C, or ⌘C on a Mac. Emotes are copied as their names.'
		],
		[
			'Lagspike',
			'#7c9cff',
			"someone said something yesterday and I can't find it",
			'Search your logs. Chats are saved on your own computer for as long as you choose, or not at all.'
		],
		[
			'ZeroPing',
			'#e8b24c',
			"it's very dark in here",
			'There is a light theme. There are also three dark ones, and you can make your own.'
		],
		[
			'ByteBard',
			'#ff8a5c',
			'why not Chatterino?',
			'Chatterino is good too. It has been around since 2016, and it has plugins and detailed filters, which Hubbub does not. Hubbub plays the stream in the app, searches your old chats, and has one queue for AutoMod and unban requests.',
			['See them compared', '/chatterino-alternative/']
		],
		[
			'tux_tilda',
			'#7c9cff',
			'does it run on Linux?',
			'Yes, there are downloads for Fedora and Ubuntu. For other systems there is a Flatpak, so far only tried on Fedora, or you can build it yourself.',
			['See the Linux downloads', '/download/#linux']
		],
		[
			'commuter_kim',
			'#e070d8',
			'is there a phone app?',
			'There is an early test version for iPhone, and anyone can try it. The link is on the download page. There is none for Android.'
		],
		[
			'TurboToast',
			'#7fb4bd',
			'wait, are you Twitch?',
			"No, and not connected to Twitch either. You sign in on Twitch's own page."
		]
	];
</script>

<Seo
	title="Hubbub: a Twitch chat app for Windows, Mac and Linux"
	description="Keep many Twitch chats side by side, catch every mention and moderate from the keyboard. For Windows, Mac and Linux (Fedora and Ubuntu), with 7TV, BTTV and FFZ."
	app
/>

<main id="top">
	<section class="hero">
		<div class="intro">
			<h1>Twitch chat that keeps up</h1>
			<div>
				<p>
					Hubbub is a chat app for Windows, Mac and Linux (Fedora and Ubuntu). Keep many channels
					side by side, catch every mention and moderate from the keyboard, even when everyone talks
					at once.
				</p>
				<p>Use it as just a chat, or open the stream beside it when you want to.</p>
				<!-- One of these shows. The script in app.html picks which. -->
				<div class="offers">
					<a
						class="button any"
						href="/download/"
						onclick={() => track('get-it', { from: 'intro' })}
					>
						<svg viewBox="0 0 24 24" aria-hidden="true">
							<path d="M10.5 2h3v9.2l3.4-3.4L19 9.9l-7 7-7-7 2.1-2.1 3.4 3.4zM3 19h18v3H3z" />
						</svg>
						<span>Download Hubbub <small>{version} for Windows, Mac and Linux</small></span>
					</a>
					<a
						class="button windows"
						href={downloads.windows}
						onclick={() => track('download', { system: 'windows', from: 'intro' })}
					>
						<svg viewBox="0 0 24 24" aria-hidden="true">
							<path
								d="M2 2h9.5v9.5H2zM12.5 2H22v9.5h-9.5zM2 12.5h9.5V22H2zM12.5 12.5H22V22h-9.5z"
							/>
						</svg>
						<span>Download Hubbub <small>{version} for Windows</small></span>
					</a>
					<a
						class="button mac"
						href={downloads.mac}
						onclick={() => track('download', { system: 'mac', from: 'intro' })}
					>
						<svg viewBox="0 0 24 24" aria-hidden="true">
							<path
								d="M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701"
							/>
						</svg>
						<span>Download Hubbub <small>{version} for Mac with Apple chip</small></span>
					</a>
					<a
						class="button linux"
						href="/download/#linux"
						onclick={() => track('get-it', { from: 'intro' })}
					>
						<svg viewBox="0 0 24 24" aria-hidden="true">
							<path d="M10.5 2h3v9.2l3.4-3.4L19 9.9l-7 7-7-7 2.1-2.1 3.4 3.4zM3 19h18v3H3z" />
						</svg>
						<span>Download Hubbub <small>{version} for Fedora or Ubuntu</small></span>
					</a>
					<a
						class="button iphone"
						href={iphone}
						onclick={() => track('download', { system: 'iphone', from: 'intro' })}
					>
						<svg viewBox="0 0 24 24" aria-hidden="true">
							<path
								d="M8 1h8a3 3 0 0 1 3 3v16a3 3 0 0 1-3 3H8a3 3 0 0 1-3-3V4a3 3 0 0 1 3-3zm-.5 4v13h9V5zM10.5 19.7V21h3v-1.3z"
							/>
						</svg>
						<span>Try it on iPhone <small>Test version, needs iOS 26</small></span>
					</a>
				</div>
				<p class="terms">
					<!-- The iPhone app is free to test, but its code isn't public. -->
					<span class="computer">Free and open source.</span>
					<span class="phone">Free to test.</span>
					You can read without an account, and you sign in on Twitch's own page.
				</p>
				<p class="more">
					<a href="/download/" onclick={() => track('get-it', { from: 'more' })}>
						Other systems and install help
					</a>
				</p>
			</div>
		</div>
		<p class="light">
			At <b>200 messages a second</b>, Hubbub used about <b>2% of one processor core</b> and
			<b>92 MB of memory</b> on the Windows PC we tested.
		</p>
		<ChatDemo />
		<p class="measured">
			This is a small imitation of the app, with made-up people. The real one stays light because
			it's a program of its own, written in Rust with GPUI, and not a web page in a window.
		</p>
	</section>

	<section class="mentions">
		<div>
			<h2>Someone said your name</h2>
			<p>
				Messages that mention you are marked in the chat and gathered in one list, whichever channel
				they came from. Answer from the list, and your reply goes to the right chat. Keep it beside
				your chats, in a tab or in a window of its own.
			</p>
			<p>
				Add words of your own to watch for, get a notification when you're in another window, and
				set hours when you'd rather not.
				<a href="/twitch-mention-notifications/">Set up notifications</a>.
			</p>
		</div>
		<enhanced:img
			src="../lib/assets/mentions.png"
			sizes="(max-width: 36rem) 46rem, (max-width: 60rem) 92vw, (max-width: 108rem) 61vw, 66rem"
			alt="A chat on the left. On the right, mentions from two channels, one of them answered and a reply to another being written"
			loading="lazy"
		/>
	</section>

	<section class="people">
		<enhanced:img
			src="../lib/assets/notes.png"
			sizes="(max-width: 36rem) 40rem, (max-width: 60rem) 92vw, (max-width: 108rem) 61vw, 66rem"
			alt="A popup about someone in the chat, with when they joined, a note about them and what they wrote. Beside it is a list of notes about five people"
			loading="lazy"
		/>
		<div>
			<h2>Who was that again?</h2>
			<p>
				Click a name to see when they joined Twitch and what they've written, or
				<a href="/twitch-chat-logs/">search everything you've read</a>. You can mention, whisper,
				time out or ban them from there. Mods and streamers also see how long they've followed. Drag
				the popup out of the way, or give it a window of its own.
			</p>
			<p>
				Write a note about someone and a small icon marks them in the chat from then on. All your
				notes are in one list that you can search. Only you see them, and streamer mode hides them.
			</p>
		</div>
	</section>

	<svg class="joint" viewBox="0 0 8000 200" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
		<path d="M0 0H4100A100 100 0 0 0 4000 100A100 100 0 0 1 3900 200H0Z" />
	</svg>

	<div class="coral">
		<section id="moderating">
			<h2>Moderate without reaching for the mouse</h2>
			<p class="keys">
				Press <kbd>Ctrl</kbd> <kbd>J</kbd> (or <kbd>⌘</kbd> <kbd>J</kbd>) and the newest message is
				picked. <kbd>↑</kbd> and <kbd>↓</kbd> move to another. <kbd>1</kbd> to <kbd>5</kbd> time
				people out, for lengths you set. <kbd>B</kbd> bans, <kbd>D</kbd> removes the message,
				<kbd>U</kbd> shows what they wrote before, and <kbd>Z</kbd> takes back the ban you didn't
				mean.
				<a href="/twitch-moderation-shortcuts/">All the shortcuts</a>.
			</p>
			<enhanced:img
				src="../lib/assets/target.png"
				sizes="(max-width: 36rem) 40rem, (max-width: 94rem) 92vw, (max-width: 130rem) 87rem, 114rem"
				alt="Two chats side by side. A message is picked in the left one, with the moderating keys listed below it"
				loading="lazy"
			/>
		</section>

		<section class="queue">
			<enhanced:img
				src="../lib/assets/queue.png"
				sizes="(max-width: 36rem) 46rem, (max-width: 60rem) 92vw, (max-width: 108rem) 61vw, 66rem"
				alt="The mod queue, with an unban request and messages held by AutoMod from two channels"
				loading="lazy"
			/>
			<div>
				<h2>One queue for every channel</h2>
				<p>
					Messages held by AutoMod and requests to be unbanned arrive in one list, from all the
					channels you moderate. Allow or deny them there, without opening each chat.
				</p>
			</div>
		</section>
	</div>

	<section id="questions" class="ask">
		<h2>Ask chat</h2>
		<dl>
			{#each asked as [name, color, question, answer, more] (name)}
				<div>
					<dt><b style:color>{name}:</b> {question}</dt>
					<dd>
						<b>hubbub:</b>
						{answer}
						{#if more}<a href={more[1]}>{more[0]}</a>.{/if}
					</dd>
				</div>
			{/each}
		</dl>
	</section>
</main>

<style>
	main section {
		width: 100%;
		max-width: calc(var(--wide) + 2 * var(--edge));
		margin-inline: auto;
		padding-inline: var(--edge);
	}
	.hero {
		padding-block: clamp(1.5rem, 4vw, 3.5rem) clamp(4rem, 9vw, 8rem);
	}
	.intro {
		display: grid;
		grid-template-columns: 1.9fr 1fr;
		align-items: end;
		gap: 1.5rem 3rem;
		margin-bottom: clamp(2rem, 4vw, 3.25rem);
	}
	.intro p {
		font-size: 1.12rem;
	}
	.offers {
		display: grid;
		justify-items: start;
		margin-top: 1.2rem;
	}
	/* On top of each other, so nothing moves whichever one shows. */
	.offers .button {
		display: flex;
		grid-area: 1 / 1;
		align-items: center;
		gap: 0.9rem;
		padding-block: 0.7rem;
		font-size: 1.12rem;
		line-height: 1.3;
	}
	.offers svg {
		flex: none;
		width: 1.7rem;
		fill: currentColor;
	}
	.offers small {
		display: block;
		font-size: 0.85rem;
		font-weight: 400;
	}
	.intro .terms {
		margin-top: 0.9rem;
		font-size: 1rem;
	}
	.phone,
	:global([data-system='iphone']) .computer {
		display: none;
	}
	:global([data-system='iphone']) .phone {
		display: inline;
	}
	.intro .more {
		margin-top: 0;
		font-size: 1rem;
	}
	/* Room for a finger. */
	.more a {
		display: inline-block;
		padding-block: 0.65rem;
	}
	.windows,
	.mac,
	.linux,
	.iphone,
	:global([data-system]) .any {
		visibility: hidden;
	}
	:global([data-system='windows']) .windows,
	:global([data-system='mac']) .mac,
	:global([data-system='linux']) .linux,
	:global([data-system='iphone']) .iphone {
		visibility: visible;
	}
	.light {
		margin-bottom: 1.1rem;
	}
	.light b {
		font-weight: 600;
	}
	.measured {
		max-width: 44rem;
		margin-top: 1.4rem;
		font-size: 0.92rem;
	}

	main :global(picture) {
		display: block;
		min-width: 0;
	}
	main :global(picture img) {
		display: block;
		width: 100%;
		height: auto;
		border-radius: 0.7rem;
	}
	section p + p {
		margin-top: 1rem;
	}

	.mentions,
	.people,
	.queue {
		display: grid;
		align-items: center;
		gap: 2.5rem clamp(2rem, 5vw, 5rem);
	}
	.mentions {
		grid-template-columns: 1fr 1.6fr;
		padding-bottom: clamp(3rem, 7vw, 6rem);
	}
	.people,
	.queue {
		grid-template-columns: 1.6fr 1fr;
	}
	.people {
		padding-block: clamp(1rem, 3vw, 3rem) clamp(3rem, 7vw, 6rem);
	}
	.queue {
		padding-block: clamp(4rem, 9vw, 8rem);
	}
	.mentions h2,
	.people h2,
	.queue h2 {
		margin-bottom: 1.4rem;
	}

	/* Let these run off the page, unless the edge is too far away. */
	@media (min-width: 60.01rem) and (max-width: 112rem) {
		.people :global(picture),
		.queue :global(picture) {
			margin-left: calc(-1 * max(var(--edge), (100vw - var(--wide)) / 2) - 3rem);
		}
	}

	/* The two halves of the logo, locking into each other. */
	.joint {
		display: block;
		width: 100%;
		height: clamp(5rem, 16vw, 14rem);
		margin-block: -1px;
		/* Mint at the very top, or the edge shows as a thin line. */
		background: linear-gradient(var(--mint) 2px, var(--coral) 2px);
		fill: var(--mint);
	}

	.coral {
		background: var(--coral);
	}
	#moderating {
		padding-top: clamp(1.5rem, 4vw, 3rem);
	}
	#moderating h2 {
		max-width: 17ch;
	}
	#moderating .keys {
		max-width: 46rem;
		margin-block: 2rem 3rem;
		font-size: clamp(1.15rem, 1.8vw, 1.4rem);
		line-height: 1.75;
	}

	main {
		overflow-x: clip;
	}
	main .ask {
		max-width: none;
		padding-block: clamp(4rem, 9vw, 8rem);
		padding-inline: max(var(--edge), (100% - var(--wide)) / 2);
		background: var(--ink);
		color: var(--cream);
	}
	.ask dl {
		display: grid;
		gap: 1.5rem;
		margin-top: 2.5rem;
		font-size: clamp(1.15rem, 1.9vw, 1.5rem);
		line-height: 1.4;
	}
	.ask dt,
	.ask dd {
		max-width: 52rem;
	}
	.ask dd {
		margin-top: 0.15rem;
	}
	.ask dd b {
		color: var(--mint);
	}

	@media (max-width: 60rem) {
		.intro,
		.mentions,
		.people,
		.queue {
			grid-template-columns: 1fr;
		}
		.people > div,
		.queue > div {
			order: -1;
		}
	}
	@media (max-width: 36rem) {
		/* Show the part that matters at a size one can read. */
		main :global(picture img) {
			height: 21rem;
			object-fit: cover;
			object-position: left bottom;
		}
		.mentions :global(picture img),
		.queue :global(picture img) {
			object-position: right top;
		}
		/* The whole list. */
		.mentions :global(picture img) {
			height: 18.5rem;
		}
		/* The popup. */
		.people :global(picture img) {
			object-position: 48% top;
		}
	}
</style>
