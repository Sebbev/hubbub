<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
</script>

<Seo
	title="Get notified when you're mentioned in Twitch chat | Hubbub"
	description="How to get a desktop notification when someone says your name in Twitch chat, find the ones you missed, and answer them all from one list."
/>

<Article title="Get notified when someone mentions you in Twitch chat">
	<p>
		Twitch's own notifications are mostly about channels going live. To hear about it when someone
		writes your name in a chat, you need a chat app or a browser extension that watches for it.
	</p>

	<h2>Ways to do it</h2>
	<ul>
		<li>
			<b>A chat app.</b> It stays connected to the chats you've opened, so you don't need a browser
			tab for each. Hubbub does this, and so does
			<a href="https://chatterino.com/">Chatterino</a>.
		</li>
		<li>
			<b>A browser extension.</b> Fine if you keep Twitch open in a tab anyway. Look at when it was last
			updated, and at what it asks permission to read, before you add one.
		</li>
	</ul>
	<p>
		Either way, only chats that are open somewhere are watched. Nothing here can tell you about a
		mention in a channel you haven't opened.
	</p>

	<h2>Set it up in Hubbub</h2>
	<ol>
		<li>
			Sign in under Settings, Account. That's how Hubbub knows your name. You can also skip this and
			add your name as a keyword.
		</li>
		<li>Open the chats you want to watch, in tabs or side by side.</li>
		<li>Under Settings, Notifications, see that "Desktop notifications" is on.</li>
		<li>
			Under Settings, Chats and logs, turn on "Keep chats running with the window closed" if you
			want to hear about mentions then too.
		</li>
	</ol>
	<p>
		You get a notification when the chat isn't the one you're looking at. It shows who wrote, where,
		and what they said. Click it to go to that chat.
	</p>

	<h2>Nicknames and other words</h2>
	<p>
		People don't always spell out your whole name. Add nicknames, or words like "giveaway", as
		keywords and they count as mentions too. Only whole words match, so "ann" doesn't react to
		"announcement".
	</p>

	<h2>Find a mention you missed, and answer it</h2>
	<p>
		Every mention is also marked in the chat and put in one list, whichever channel it came from.
		Open it with <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>M</kbd>, or <kbd>⌘</kbd> <kbd>Shift</kbd>
		<kbd>M</kbd> on a Mac. Click the channel above a mention to go to that chat.
	</p>
	<p>
		To answer, press the arrow beside the mention and write. Your answer goes to the chat it came
		from, as a normal Twitch reply. The mention then shows what you wrote, so you can see which ones
		are left.
	</p>
	<enhanced:img
		src="../../lib/assets/mentions.png"
		sizes="(max-width: 60rem) 92vw, 52rem"
		alt="A chat on the left. On the right, mentions from two channels, one of them answered and a reply to another being written"
		loading="lazy"
	/>
	<p>
		Want them in sight all the time? Press <b>+</b> and choose Mentions, and the list gets a tab. From
		there you can put it beside a chat, or in a window of its own on another screen.
	</p>

	<h2>When you'd rather not know</h2>
	<ul>
		<li><b>Quiet hours</b> stop notifications between two times you choose.</li>
		<li><b>Mute</b> a single channel, and it neither counts nor notifies.</li>
		<li>
			<b>Streamer mode</b> stops them while OBS or a similar program runs, so nothing pops up on your
			stream.
		</li>
		<li>A busy chat gives you one notification every five seconds at most.</li>
	</ul>
	<p>The mentions still end up in the list, so you can read them later.</p>

	<h2>When a channel goes live</h2>
	<p>
		Press the bell beside a channel in the Live panel, and Hubbub tells you when it starts. You need
		to be signed in for that.
	</p>
	<p>
		Reading more than a few channels? See <a href="/multiple-twitch-chats/">
			how to keep several chats open at once
		</a>.
	</p>
</Article>
