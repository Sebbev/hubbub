<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';

	const picked = [
		['↑ ↓', 'Pick another message'],
		['1 to 5', 'Time out: 1 second, 1 minute, 10 minutes, 1 hour or 1 day'],
		['B', 'Ban'],
		['D', 'Remove the message'],
		['Z', 'Undo the last timeout or ban'],
		['U', 'See what this person wrote before'],
		['R', 'Reply'],
		['C', 'Copy the message'],
		['Esc', 'Go back to writing']
	];
	const queue = [
		['↑ ↓', 'Pick another item'],
		['A', 'Allow the message, or unban'],
		['D', 'Deny the message, or keep the ban'],
		['U', 'See what this person wrote before']
	];
	const anywhere = [
		['Pick the newest message', 'Ctrl J', '⌘ J'],
		['Open the mod queue', 'Ctrl Shift U', '⌘ Shift U'],
		['Undo the last timeout or ban', 'Ctrl Alt Z', '⌘ Option Z'],
		['Open mentions', 'Ctrl Shift M', '⌘ Shift M'],
		['Open your notes about people', 'Ctrl Shift N', '⌘ Shift N'],
		['Search the chat logs', 'Ctrl F', '⌘ F'],
		['Next tab', 'Ctrl Tab', 'Ctrl Tab']
	];
	const commands = [
		[
			'/timeout name 10m reason',
			'Time out. Without a length it is 10 minutes, and two weeks at most'
		],
		['/ban name reason', 'Ban'],
		['/unban name', 'End a ban or a timeout'],
		['/user name', 'See what this person wrote before']
	];
</script>

<Seo
	title="Moderate Twitch chat with keyboard shortcuts | Hubbub"
	description="Time out, ban, remove messages and clear the AutoMod queue without the mouse. Every moderation shortcut and chat command in Hubbub, a desktop chat app."
/>

{#snippet keys(text: string)}
	{#each text.split(' ') as part, i (i)}
		{#if part === 'to'}{' to '}{:else}<kbd>{part}</kbd>{' '}{/if}
	{/each}
{/snippet}

{#snippet table(rows: string[][])}
	<div class="table">
		<table>
			<tbody>
				{#each rows as [key, what] (key)}
					<tr><th scope="row">{@render keys(key)}</th><td>{what}</td></tr>
				{/each}
			</tbody>
		</table>
	</div>
{/snippet}

<Article title="Moderate Twitch chat from the keyboard">
	<p>
		In a fast chat, the message you're aiming at has moved before you click it. In Hubbub you pick a
		message with the keyboard instead. It stays picked while the chat moves on, and one key acts on
		it.
	</p>

	<h2>Pick a message, then press a key</h2>
	<p>
		<kbd>Ctrl</kbd> <kbd>J</kbd> picks the newest message (<kbd>⌘</kbd> <kbd>J</kbd> on a Mac). After
		that:
	</p>
	{@render table(picked)}
	<p>
		You choose the timeout lengths in the settings, up to nine of them. Hubbub asks once more before
		it bans, unless you turn that off.
	</p>

	<h2>Work through the mod queue</h2>
	<p>
		The queue holds messages stopped by AutoMod and requests to be unbanned, from every channel you
		moderate.
	</p>
	{@render table(queue)}

	<h2>From anywhere in the app</h2>
	<div class="table">
		<table>
			<thead>
				<tr>
					<th scope="col">Action</th><th scope="col">Windows and Fedora</th><th scope="col">Mac</th>
				</tr>
			</thead>
			<tbody>
				{#each anywhere as [what, windows, mac] (what)}
					<tr>
						<th scope="row">{what}</th>
						<td>{@render keys(windows)}</td>
						<td>{@render keys(mac)}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
	<p>All of these can be changed to keys you prefer.</p>

	<h2>Or write a command</h2>
	<p>
		Lengths are written like 30s, 10m, 1h or 2d. There is also a
		<a href="/twitch-mod-commands/">list of all the commands Twitch has for mods</a>.
	</p>
	<div class="table">
		<table>
			<tbody>
				{#each commands as [command, what] (command)}
					<tr><th scope="row"><code>{command}</code></th><td>{what}</td></tr>
				{/each}
			</tbody>
		</table>
	</div>
	<p>
		Moderating <a href="/multiple-twitch-chats/">several channels at once</a>? They can sit side by
		side.
	</p>
</Article>
