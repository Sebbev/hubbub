<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
	import { downloads, systems } from '#lib/site.js';

	// Chatterino's column comes from its own site and wiki. Check both when this changes.
	const rows = [
		['Runs on', systems, 'Windows, Mac, Linux and FreeBSD'],
		['Several chats in one tab', 'Yes', 'Yes'],
		['7TV, BTTV and FFZ emotes', 'Yes', 'Yes'],
		['All mentions in one place', 'Yes', 'Yes'],
		['Chat logs', 'Yes, searchable in the app', 'Yes, as text files'],
		[
			'AutoMod messages from every channel in one place',
			'Yes',
			'Yes, for the channels you have open'
		],
		['Unban requests in the app', 'Yes', 'Not in its documentation'],
		['List of live channels', 'Yes, everyone you follow, with pictures', 'Yes'],
		['Watch the stream in the app', 'Yes', 'Opens your browser or another player'],
		['Filter language for messages', 'No', 'Yes'],
		['Plugins', 'No', 'Yes, in Lua'],
		['Link previews and image uploads', 'No', 'Yes, off until you turn them on']
	];
</script>

<Seo
	title="A Chatterino alternative? Hubbub and Chatterino compared"
	description="What Hubbub and Chatterino share, what only one of them has, and which Twitch chat app fits you. Written by the makers of Hubbub, including when to pick Chatterino."
/>

<Article title="Hubbub or Chatterino?">
	<p>
		Chatterino is a well-known Twitch chat app and a good one. We make Hubbub, so read this with
		that in mind. Here is what they share, and where they differ.
	</p>

	<div class="table">
		<table>
			<thead>
				<tr><td></td><th scope="col">Hubbub</th><th scope="col">Chatterino</th></tr>
			</thead>
			<tbody>
				{#each rows as [what, hubbub, chatterino] (what)}
					<tr><th scope="row">{what}</th><td>{hubbub}</td><td>{chatterino}</td></tr>
				{/each}
			</tbody>
		</table>
	</div>
	<p>
		From <a href="https://chatterino.com/">Chatterino's site</a>,
		<a href="https://wiki.chatterino.com/">wiki</a> and
		<a href="https://github.com/Chatterino/chatterino2/blob/master/CHANGELOG.md">list of changes</a>
		in December 2026.
	</p>

	<h2>Pick Chatterino if</h2>
	<ul>
		<li>you're on {downloads.mac ? 'Linux' : 'a Mac or Linux'},</li>
		<li>you want plugins, or detailed rules for which messages to show,</li>
		<li>you want something with years of use behind it.</li>
	</ul>

	<h2>Pick Hubbub if</h2>
	<ul>
		<li>
			you want AutoMod and unban requests in one queue, with
			<a href="/twitch-moderation-shortcuts/">a key for each action</a>,
		</li>
		<li>you want the stream and the chats in the same app,</li>
		<li>you'd like to search old chat logs without leaving the app.</li>
	</ul>
	<p>You can have both installed. They don't get in each other's way.</p>
</Article>
