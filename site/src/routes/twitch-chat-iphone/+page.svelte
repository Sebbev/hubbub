<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
	import { iphone } from '#lib/site.js';
	import { track } from '#lib/track.js';
</script>

<Seo
	title="Twitch chat on iPhone with 7TV, BTTV and FFZ | Hubbub"
	description="See 7TV, BetterTTV and FrankerFaceZ emotes in Twitch chat on your iPhone. How it works, and how to try Hubbub's early test version for iOS 26."
/>

<Article title="Twitch chat on iPhone, with 7TV, BTTV and FFZ">
	<p>
		Twitch's own app only shows Twitch's emotes, so the rest of the chat is words like "Clap" and
		"catJAM". To see them as pictures on an iPhone, you need another app. We make one, and it's an
		early test version.
	</p>
	<p>
		<a
			class="button"
			href={iphone}
			onclick={() => track('download', { system: 'iphone', from: 'iphone' })}
		>
			Try Hubbub on iPhone
		</a>
	</p>
	<p>It needs iOS 26 or newer. Anyone can join the test.</p>

	<h2>What it does</h2>
	<ul>
		<li>
			<b>Emotes</b> from 7TV, BetterTTV, FrankerFaceZ and Twitch. You can turn off any of the first three.
		</li>
		<li><b>Your channels</b> in a list, so they are there the next time you open the app.</li>
		<li><b>The stream</b>, in Twitch's own player.</li>
		<li><b>Moderating</b>, in the channels where you are a mod.</li>
		<li>
			<b>Old messages</b>, kept on your phone for 90 days. You can choose another time, or not to
			keep any.
		</li>
		<li><b>Hiding</b> people and words you don't want to see.</li>
	</ul>

	<h2>Do I have to sign in?</h2>
	<p>
		Not to read. To write or moderate, you sign in on Twitch's own page, so Hubbub never sees your
		password. The <a href="/privacy/#iphone">privacy page</a> says what stays on your phone.
	</p>

	<h2>How to join the test</h2>
	<ol>
		<li>Get TestFlight from the App Store. It is Apple's own app for trying apps early.</li>
		<li>
			Open <a
				href={iphone}
				onclick={() => track('download', { system: 'iphone', from: 'iphone-steps' })}
			>
				the page for Hubbub's test
			</a> on your iPhone and accept.
		</li>
		<li>Press Install. New versions come through TestFlight too.</li>
	</ol>
	<p>
		It is early, so some things will be missing or break. Tell us through TestFlight, or
		<a href="/support/">write to us</a>.
	</p>

	<h2>On a computer too</h2>
	<p>
		Hubbub started as an app for computers, and does more there. You can have
		<a href="/multiple-twitch-chats/">many chats side by side</a> and
		<a href="/twitch-moderation-shortcuts/">moderate from the keyboard</a>.
		<a href="/">See what it looks like</a>.
	</p>
</Article>

<style>
	b {
		font-weight: 600;
	}
</style>
