<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
</script>

<Seo
	title="Multiple Twitch chats at once, in one window or many | Hubbub"
	description="The popout chat link for any Twitch channel, how to get chat in a separate window or on a second monitor, and how to read many chats side by side."
/>

<Article title="Several Twitch chats at once">
	<p>
		Twitch shows one chat per page. To follow several, either open each chat in a browser window of
		its own, or use a chat app that puts them next to each other.
	</p>

	<h2>Pop out a chat in your browser</h2>
	<p>
		Every channel has a page with only its chat. Put the channel's name in this address and open it
		in a new window:
	</p>
	<p><code>https://www.twitch.tv/popout/<b>channel</b>/chat</code></p>
	<p>
		Arrange the windows beside each other and you're done. It's free, needs nothing installed, and
		is fine for two or three chats. You arrange the windows yourself, though, and each one only
		knows about its own mentions.
	</p>

	<h2>On a second monitor, or on top of a game</h2>
	<p>
		A popped-out chat is a normal window, so drag it to the screen you want. To keep it above other
		windows on Windows, Microsoft's free PowerToys has
		<a href="https://learn.microsoft.com/en-us/windows/powertoys/always-on-top">Always On Top</a>:
		click the chat and press <kbd>Win</kbd> <kbd>Ctrl</kbd> <kbd>T</kbd>. It works for Hubbub's
		windows too. A game may still cover it unless the game runs in a window or borderless.
	</p>

	<h2>Many chats in one window with Hubbub</h2>
	<p>Hubbub is a desktop chat app where many chats share a window. You can combine:</p>
	<ul>
		<li>
			<b>Tabs</b>, for chats you check now and then. A tab shows when there's something new, and how
			many times you were mentioned.
		</li>
		<li>
			<b>Splits</b>, for chats you read together. Drag a tab onto a chat, and it goes beside, above
			or below it. Or use the keyboard: <kbd>Ctrl</kbd> <kbd>D</kbd> adds one to the right, and
			<kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>D</kbd> one below. On a Mac, use <kbd>⌘</kbd>
			instead of <kbd>Ctrl</kbd>.
		</li>
		<li>
			<b>Separate windows</b>, for another screen. Drag a chat or a whole tab out of the window and
			let go. A button at the top of each moves it back.
		</li>
	</ul>
	<enhanced:img
		src="../../lib/assets/split.png"
		sizes="(max-width: 60rem) 92vw, 52rem"
		alt="A tab being dragged onto a chat in Hubbub. The right half is marked, which is where the new chat will go"
		loading="lazy"
	/>
	<p>
		When you find an arrangement you like, save it under a name. You could have one for evenings and
		another for a tournament with a dozen channels.
	</p>
	<p>
		Mentions from all of the chats end up in
		<a href="/twitch-mention-notifications/">one list</a> that you can answer from, and the chats can
		keep running with the window closed.
	</p>

	<h2>Does it slow the computer down?</h2>
	<p>
		We ran Hubbub on a Windows PC with 200 messages coming in every second. It used about 2% of one
		processor core and 92 MB of memory. Most channels are far quieter than that.
	</p>

	<h2>Twitch together with YouTube or Kick?</h2>
	<p>
		"Multi chat" can also mean one chat that mixes several sites. Hubbub doesn't do that. It is only
		for Twitch.
	</p>

	<h2>If you moderate them all</h2>
	<p>
		Held messages and unban requests from every channel arrive in one queue, and
		<a href="/twitch-moderation-shortcuts/">each action has a key</a>.
	</p>
</Article>

<style>
	code {
		font-family: Consolas, Menlo, monospace;
		font-size: 0.95em;
		overflow-wrap: anywhere;
	}
</style>
