<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
</script>

<Seo
	title="How to keep several Twitch chats open at once | Hubbub"
	description="Two ways to read many Twitch chats at the same time: Twitch's own popout chat in browser windows, or a desktop app that puts them side by side."
/>

<Article title="Several Twitch chats at once">
	<p>
		Twitch shows one chat per page. To follow several, either open each chat in a browser window of
		its own, or use a chat app that puts them next to each other.
	</p>

	<h2>In your browser</h2>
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

	<h2>In Hubbub</h2>
	<p>Hubbub is a desktop chat app where many chats share a window. You can combine:</p>
	<ul>
		<li>
			<b>Tabs</b>, for chats you check now and then. A tab shows when there's something new, and how
			many times you were mentioned.
		</li>
		<li>
			<b>Splits</b>, for chats you read together. <kbd>Ctrl</kbd> <kbd>D</kbd> adds one to the
			right, and <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>D</kbd> one below.
		</li>
		<li><b>Separate windows</b>, for a chat you want on another screen.</li>
	</ul>
	<p>
		When you find an arrangement you like, save it under a name. You could have one for evenings and
		another for a tournament with a dozen channels.
	</p>
	<p>
		Mentions from all of the chats end up in <a href="/">one list</a>, and the chats can keep
		running with the window closed.
	</p>

	<h2>Does it slow the computer down?</h2>
	<p>
		We ran Hubbub on a Windows PC with 200 messages coming in every second. It used about 2% of one
		processor core and 92 MB of memory. Most channels are far quieter than that.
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
