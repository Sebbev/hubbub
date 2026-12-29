<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Email from '#lib/Email.svelte';
	import Seo from '#lib/Seo.svelte';
</script>

<Seo
	title="Privacy | Hubbub"
	description="What Hubbub keeps on your computer or iPhone and which services it talks to. There is no Hubbub account and no Hubbub server that receives your chats."
/>

<Article title="Privacy">
	<p>
		There is no Hubbub account, and no server of ours that your chats pass through. The app talks to
		Twitch directly.
	</p>
	<p>
		The next two parts are about Hubbub for Windows, Mac and Fedora. The iPhone test version differs
		in some ways, and has <a href="#iphone">a part of its own</a>.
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

	<h2 id="iphone">On the iPhone</h2>
	<p>
		Hubbub for iPhone is an early test version. There is no Hubbub account or server of ours there
		either. These things stay on your phone:
	</p>
	<ul>
		<li>Your settings and your list of channels, in the app's own storage.</li>
		<li>
			Chat logs, also in the app's own storage. They are kept for 90 days, unless you choose another
			time or turn them off in Settings. Messages that are deleted on Twitch stay in them, marked as
			deleted. You can delete all the logs at once.
		</li>
		<li>
			Your sign-in. You approve Hubbub on Twitch's page, and the key Twitch gives back is stored in
			the iPhone's Keychain, for that phone only. Signing out deletes it and ends Hubbub's access at
			Twitch, but leaves your chat logs.
		</li>
		<li>The people and words you hide.</li>
		<li>The player's cookies, kept apart from Safari's.</li>
	</ul>
	<p>
		The app talks to Twitch, BetterTTV, FrankerFaceZ, 7TV and api.ivr.fi for the same things as on
		the computer. Each of the three emote services can be turned off in Settings, and then it isn't
		asked. The app doesn't ask GitHub for new versions, because updates come through Apple's
		TestFlight.
	</p>
	<p>Reporting a message opens Twitch's own report page. Hubbub sends nothing itself.</p>
	<p>
		Apple gives us crash reports, numbers on how the test version is used, and any feedback you send
		through TestFlight. That comes from TestFlight, not from Hubbub itself.
	</p>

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

	<h2>Questions</h2>
	<p>
		Write to <Email />. We then get your email address and what you write.
	</p>
</Article>
