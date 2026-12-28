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
		<li>Your notes about people. They are never sent anywhere, and streamer mode hides them.</li>
		<li>The player's cookies, kept apart from your browser's.</li>
	</ul>

	<h2>Who the app talks to</h2>
	<ul>
		<li>Twitch, for chat, moderation, the player and its emotes.</li>
		<li>
			BetterTTV, FrankerFaceZ and 7TV, to load emotes. They can see which channel's emotes are asked
			for, and your IP address, as with any website. Each can be turned off under Settings,
			Appearance, and then it isn't asked.
		</li>
		<li>api.ivr.fi, for pictures of chat badges when you aren't signed in.</li>
		<li>
			GitHub, to see if there is a new version, when the app starts and once a day. It sees your IP
			address, but the app sends nothing about you. You can turn this off under Settings, Updates.
			"Send feedback" opens a public page there with your Hubbub and system versions filled in, and
			nothing is sent until you press the button on that page.
		</li>
	</ul>

	<h2>This website</h2>
	<p>
		We count visits with Umami, which runs on our own server. It sets no cookies and doesn't follow
		you to other websites. It saves which pages are opened, which site you came from, roughly where
		you are, your language, and your type of browser, system and screen. Your IP address is used to
		work out the place and to tell visitors apart, but isn't saved with the visit.
	</p>
	<p>If your browser sends "Do Not Track", your visit isn't counted.</p>
	<p>
		We also count when someone presses "Get it", a download or a link to GitHub, and when they try
		the example chat: its speed, its theme and that a message was sent. What you write there never
		leaves the page.
	</p>
</Article>
