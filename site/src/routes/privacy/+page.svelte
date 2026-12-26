<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
</script>

<Seo
	title="Privacy | Hubbub"
	description="What Hubbub keeps on your computer and which services it talks to. There is no Hubbub account and no Hubbub server that receives your chats."
/>

<Article title="Privacy">
	<p>
		There is no Hubbub account, and no server of ours that your chats pass through. The app talks to
		Twitch directly.
	</p>

	<h2>What stays on your computer</h2>
	<ul>
		<li>Your settings.</li>
		<li>
			Chat logs, if you keep them. You choose for how long, and can turn them off for everything or
			for one channel.
		</li>
		<li>
			Your sign-in. You approve Hubbub on Twitch's page, and the key Twitch gives back is stored in
			your computer's own password store.
		</li>
		<li>The player's cookies, kept apart from your browser's.</li>
	</ul>

	<h2>Who the app talks to</h2>
	<ul>
		<li>Twitch, for chat, moderation, the player and its emotes.</li>
		<li>
			BetterTTV, FrankerFaceZ and 7TV, to load emotes. They can see which channel's emotes are asked
			for, and your IP address, as with any website.
		</li>
		<li>api.ivr.fi, for pictures of chat badges when you aren't signed in.</li>
	</ul>

	<h2>This website</h2>
	<p>
		It sets no cookies and has no tracking. What you write in the example chat never leaves the
		page.
	</p>
</Article>
