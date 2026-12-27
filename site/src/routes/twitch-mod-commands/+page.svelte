<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';

	// From "Chat Commands" and "How to Manage Harassment in Chat" on help.twitch.tv. The last value
	// says if Hubbub knows the command too; see BUILT_IN in crates/app/src/commands.rs.
	type Rows = [command: string, what: string, hubbub?: boolean][];
	const people: Rows = [
		[
			'/timeout name 600',
			'Time out for this many seconds. Without a number it is 10 minutes',
			true
		],
		['/ban name', 'Ban until someone lifts it', true],
		['/unban name', 'End a ban or a timeout', true],
		['/warn name', 'Send a warning they must accept before they can write again'],
		[
			'/user name',
			'Open their card, with what they wrote here and earlier timeouts and bans',
			true
		],
		['/monitor name', 'Keep an eye on what they write. /unmonitor stops it'],
		['/restrict name', 'Hold back what they write. /unrestrict stops it']
	];
	const chat: Rows = [
		['/slow 30', 'Everyone waits this many seconds between messages', true],
		['/slowoff', 'Turn slow mode off', true],
		['/followers 30m', 'Only people who have followed this long can write, up to 3 months', true],
		['/followersoff', 'Turn it off', true],
		['/subscribers', 'Only subscribers can write', true],
		['/subscribersoff', 'Turn it off', true],
		['/emoteonly', 'Only emotes are allowed', true],
		['/emoteonlyoff', 'Turn it off', true],
		['/uniquechat', 'Stop repeated messages', true],
		['/uniquechatoff', 'Allow them again', true],
		['/clear', 'Empty the chat for everyone']
	];
	const attention: Rows = [
		['/announce text', 'A message that stands out in the chat'],
		['/pin text', 'Keep a message at the top for a while'],
		['/shoutout name', "Show another streamer's channel with a follow button"],
		['/poll', 'Set up a poll. /endpoll ends it'],
		['/prediction', 'Set up a prediction, or end it'],
		['/requests', 'Open the queue of Channel Points rewards']
	];
	const editors: Rows = [
		['/raid name', 'Send the viewers to another channel. /unraid cancels'],
		['/commercial 60', 'Run ads for 30, 60, 90, 120, 150 or 180 seconds'],
		['/marker text', 'Mark this moment, to find it when editing'],
		['/goal', 'Manage a follower or sub goal']
	];
	const streamer: Rows = [
		['/mod name', 'Make someone a moderator. /unmod takes it back'],
		['/vip name', 'Make someone a VIP. /unvip takes it back']
	];
</script>

<Seo
	title="Twitch mod commands: the full list, with examples | Hubbub"
	description="Every Twitch command for moderators, with examples: timeout, ban, slow mode, followers-only, shoutout and more. And why mods can't change the title with one."
/>

{#snippet table(rows: Rows, mark = false)}
	<div class="table">
		<table>
			<thead>
				<tr>
					<th scope="col">Command</th>
					<th scope="col">What it does</th>
					{#if mark}<th scope="col">In Hubbub</th>{/if}
				</tr>
			</thead>
			<tbody>
				{#each rows as [command, what, hubbub] (command)}
					<tr>
						<th scope="row"><code>{command}</code></th>
						<td>{what}</td>
						{#if mark}<td>{hubbub ? 'Yes' : 'No'}</td>{/if}
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
{/snippet}

<Article title="Twitch mod commands">
	<p>
		Write these in the chat of a channel you moderate and press Enter. Streamers can use all of them
		in their own channel. Swap "name" for a username.
	</p>
	<p>
		They're Twitch's own commands, so they work on its website without a bot. The last column says
		which ones you can also write in Hubbub, our chat app.
	</p>

	<h2>Someone is misbehaving</h2>
	{@render table(people, true)}
	<p>
		Timed out the wrong person? Write <code>/unban name</code>, or time them out again for one
		second:
		<code>/timeout name 1</code>. The new timeout replaces the old one.
	</p>

	<h3>Timeout lengths in seconds</h3>
	<div class="table">
		<table>
			<tbody>
				<tr><th scope="row">1 minute</th><td><code>/timeout name 60</code></td></tr>
				<tr><th scope="row">10 minutes</th><td><code>/timeout name 600</code></td></tr>
				<tr><th scope="row">1 hour</th><td><code>/timeout name 3600</code></td></tr>
				<tr><th scope="row">1 day</th><td><code>/timeout name 86400</code></td></tr>
				<tr><th scope="row">1 week</th><td><code>/timeout name 604800</code></td></tr>
			</tbody>
		</table>
	</div>
	<p>In Hubbub you can also write 10m, 1h or 7d, and a reason after it.</p>

	<h2>The whole chat is too much</h2>
	{@render table(chat, true)}
	<p>
		After an unfriendly raid, Twitch suggests followers-only with 10 or 30 minutes. New arrivals
		can't write, and regulars who follow the channel don't notice.
	</p>

	<h2>Get the chat's attention</h2>
	{@render table(attention)}

	<h2>Can mods change the title or category?</h2>
	<p>
		Not with a command of Twitch's own. There is none for the title or the category. Two other ways
		work:
	</p>
	<ul>
		<li>
			<b>Become an editor.</b> The streamer gives you that role under Community, Roles Manager in their
			Creator Dashboard. Editors can change the title, category and tags there.
		</li>
		<li>
			<b>Use the channel's bot.</b> Many bots have commands for it that start with an exclamation
			mark, often <code>!title</code> and <code>!game</code>. They differ between bots, so ask which
			one the channel has.
		</li>
	</ul>

	<h2>For editors and the streamer</h2>
	<p>These don't come with being a moderator. Ads are only for Affiliates and Partners.</p>
	{@render table(editors)}
	<p>These are for the streamer. Lead moderators can give out both roles too:</p>
	{@render table(streamer)}

	<h2>"Unrecognized command"</h2>
	<p>
		Either it's misspelled or it doesn't exist. Commands you aren't allowed to use don't show up at
		all. Write a single <code>/</code> to see the ones you have.
	</p>

	<h2>Faster than writing</h2>
	<p>
		By the time you've written a name, the chat has moved on. In Hubbub you can pick a message and
		time out, ban or remove it <a href="/twitch-moderation-shortcuts/">with a single key</a>, and
		see messages held by AutoMod from all your channels in one queue.
	</p>
	<p>
		The commands are from Twitch's
		<a href="https://help.twitch.tv/s/article/chat-commands">list of chat commands</a>, its
		<a href="https://help.twitch.tv/s/article/Managing-Roles-for-your-Channel">page about roles</a>
		and its
		<a href="https://help.twitch.tv/s/article/how-to-manage-harassment-in-chat">
			guide to dealing with harassment
		</a>, as they were in December 2026.
	</p>
</Article>
