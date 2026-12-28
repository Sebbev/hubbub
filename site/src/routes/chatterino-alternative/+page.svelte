<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
	import { downloads, systems } from '#lib/site.js';

	// The other columns come from each app's own site, help and list of changes. Check them when
	// this changes.
	const none = 'Not in its documentation';
	const rows = [
		[
			'Runs on',
			downloads.mac ? `${systems} with an Apple chip` : systems,
			'Windows, Mac, Linux and FreeBSD',
			'Windows, Mac and Linux, with Java'
		],
		['Several chats in one tab', 'Yes', 'Yes', 'Yes, as split views'],
		['Chats in windows of their own', 'Yes, drag them out', 'Yes', 'Yes, drag them out'],
		['7TV, BTTV and FFZ emotes', 'Yes', 'Yes', 'Yes'],
		['FFZ emote effects, such as ffzW', 'Yes', none, none],
		['All mentions in one place', 'Yes', 'Yes', 'Yes, in its Highlights window'],
		['Notes about people', 'Yes', 'Yes', 'Yes'],
		['Chat logs', 'Yes, searchable in the app', 'Yes, as text files', 'Yes, as text files'],
		[
			'AutoMod messages from every channel in one place',
			'Yes',
			'Yes, for the channels you have open',
			'One channel at a time'
		],
		['Unban requests in the app', 'Yes', none, none],
		['List of live channels', 'Yes, everyone you follow, with pictures', 'Yes', 'Yes'],
		[
			'Watch the stream in the app',
			'Yes, beside the chats',
			'Opens your browser or another player',
			'Opens your browser or another player'
		],
		[
			'Hides private things while you stream',
			'Yes, by itself when OBS runs',
			'Yes, by itself when OBS runs',
			none
		],
		[
			'Buttons of your own for moderating',
			'No, but your own timeout lengths and keys',
			'Yes',
			'Yes'
		],
		['Filter language for messages', 'No', 'Yes', 'Yes, for what to highlight or ignore'],
		['Plugins', 'No', 'Yes, in Lua', none],
		['Link previews and image uploads', 'No', 'Yes, off until you turn them on', none]
	];
</script>

<Seo
	title="Chatterino alternatives: Hubbub, Chatterino and Chatty"
	description="Three Twitch chat apps for the desktop compared: Hubbub, Chatterino and Chatty. What each one has, and when to pick which. Written by the makers of Hubbub."
/>

<Article title="Hubbub, Chatterino or Chatty?">
	<p>
		Chatterino and Chatty are well-known Twitch chat apps, and good ones. We make Hubbub, so read
		this with that in mind. Here is what they share, and where they differ.
	</p>

	<div class="table">
		<table>
			<thead>
				<tr>
					<td></td><th scope="col">Hubbub</th><th scope="col">Chatterino</th><th scope="col">
						Chatty
					</th>
				</tr>
			</thead>
			<tbody>
				{#each rows as [what, hubbub, chatterino, chatty] (what)}
					<tr>
						<th scope="row">{what}</th><td>{hubbub}</td><td>{chatterino}</td><td>{chatty}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
	<p>
		From <a href="https://chatterino.com/">Chatterino's site</a>,
		<a href="https://wiki.chatterino.com/">wiki</a> and
		<a href="https://github.com/Chatterino/chatterino2/blob/master/CHANGELOG.md">
			list of changes
		</a>, and from <a href="https://chatty.github.io/">Chatty's site</a> and its help, in December 2026.
		On Windows, Chatty's installer brings the Java it needs.
	</p>

	<h2>Pick Chatterino if</h2>
	<ul>
		<li>you're on {downloads.mac ? 'Linux' : 'a Mac or Linux'},</li>
		<li>you want plugins, or detailed rules for which messages to show,</li>
		<li>
			you want to adjust nearly everything, down to the moderating buttons beside each message,
		</li>
		<li>
			you want something with years of use behind it. It has been around since 2016. Hubbub is an
			early version, and Windows warns about its installer because it isn't signed yet.
		</li>
	</ul>

	<h2>Pick Chatty if</h2>
	<ul>
		<li>you want detailed rules for what to highlight,</li>
		<li>
			you moderate and want to pick messages with the keyboard on {downloads.mac
				? 'Linux'
				: 'a Mac or Linux'}.
		</li>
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
	<p>
		All three are free and open source. You can have them installed together and see which one you
		keep opening.
	</p>
</Article>
