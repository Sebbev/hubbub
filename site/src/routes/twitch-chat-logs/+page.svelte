<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';

	// Twitch's part comes from "Chat Commands" and "Mod View" on help.twitch.tv.
	const ways = [
		['Someone in a channel you moderate', 'Click their name, or write /user and the name'],
		['A stream that is still up as a video', 'Play it, and the chat plays along'],
		['Your own messages, anywhere', 'Ask Twitch for a copy of your data'],
		['Chats you read from now on', 'Save them yourself with a chat app']
	];
</script>

<Seo
	title="Twitch chat logs: how to find old messages | Hubbub"
	description="How to see Twitch chat history by username, what moderators and viewers can look up on Twitch itself, and how to keep your own searchable chat logs."
/>

<Article title="How to find old Twitch chat messages">
	<p>
		Twitch lets moderators read back what someone wrote in their channel. For everyone else there is
		no search, and what you can find depends on whose messages you're after.
	</p>

	<div class="table">
		<table>
			<thead>
				<tr><th scope="col">What you're looking for</th><th scope="col">Where to look</th></tr>
			</thead>
			<tbody>
				{#each ways as [what, where] (what)}
					<tr><th scope="row">{what}</th><td>{where}</td></tr>
				{/each}
			</tbody>
		</table>
	</div>

	<h2>If you moderate the channel</h2>
	<p>
		Write <code>/user name</code> in the chat, or click the name. The card that opens shows what that
		person wrote in this channel, and their timeouts and bans. Twitch says it goes back three and a half
		years. Notes from other moderators and their actions are kept for good.
	</p>
	<p>Streamers see the same in their own channel.</p>

	<h2>If you're a viewer</h2>
	<p>
		You can't look up another person's messages on Twitch. If the stream was saved as a video, its
		chat is replayed beside it, so you can go to the right moment and read. That works for as long
		as the video is there.
	</p>
	<p>
		Your own messages are different. Under Security and Privacy in your Twitch settings you can ask
		for a copy of your data.
	</p>
	<p>
		There are also websites that record certain channels and let anyone search them. They only have
		the channels they record, and only for as long as they are around.
	</p>

	<h2>Keep your own logs with Hubbub</h2>
	<p>
		Hubbub saves the chats you have open, on your own computer.
		<b>It starts when you first open a chat there</b>, so it can't find anything from before that or
		from channels you haven't had open.
	</p>
	<p>
		Press <kbd>Ctrl</kbd> <kbd>F</kbd> (<kbd>⌘</kbd> <kbd>F</kbd> on a Mac) to search. You can combine:
	</p>
	<ul>
		<li><b>Words</b> from the message. The beginning of a word is enough.</li>
		<li><b>Who wrote it</b>, by username.</li>
		<li><b>Where</b>, in one channel or all of them.</li>
	</ul>
	<p>
		You get the 200 newest that match, with the date and time of each. Leave the words empty and
		fill in a name to see everything that person wrote.
	</p>
	<p>
		Reading and logging work without signing in. To keep a log going while you do other things, let
		the chats run with the window closed. That's under Settings, Chats and logs.
	</p>

	<h2>How long they're kept</h2>
	<p>
		90 days, unless you choose 30 days, a year or forever. You can turn logs off for one channel or
		for all of them. They stay on your computer and are <a href="/privacy/">never sent anywhere</a>.
	</p>
	<p>
		Other people wrote these messages, so think twice before you pass a log on. Keep it for finding
		that link someone posted, or for remembering why you timed someone out.
	</p>
</Article>
