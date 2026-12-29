<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Email from '#lib/Email.svelte';
	import Seo from '#lib/Seo.svelte';
	import { code } from '#lib/site.js';
	import { track } from '#lib/track.js';
</script>

<Seo
	title="Support and contact | Hubbub"
	description="How to get help with Hubbub, the Twitch chat app: write to us by email, or report a problem or an idea on GitHub."
/>

<Article title="Support">
	<p>Questions, problems and ideas are all welcome. Write to <Email />.</p>

	<h2>If something doesn't work</h2>
	<p>These make it easier to find out why:</p>
	<ul>
		<li>What you did, what happened, and what you expected instead.</li>
		<li>
			Which version of Hubbub you have, and on what: Windows, Mac, Linux (which one) or iPhone.
		</li>
		<li>A picture of it, if it can be seen.</li>
	</ul>
	<p>We never need your Twitch password or any codes, so please don't send them.</p>

	<h2>On GitHub</h2>
	<p>
		You can also <a href="{code}/issues" onclick={() => track('github', { from: 'support' })}>
			report a problem or suggest something on GitHub
		</a>. You need an account there, and everyone can read what you write.
	</p>

	<h2>Problems with Twitch itself</h2>
	<p>
		We make Hubbub, not Twitch. For a lost account, a ban or a payment, go to
		<a href="https://help.twitch.tv/">Twitch's own help pages</a>.
	</p>
</Article>
