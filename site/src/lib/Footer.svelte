<script lang="ts">
	import { page } from '$app/state';
	import logo from '#lib/assets/favicon.svg';
	import { code, pages } from '#lib/site.js';
	import { track } from '#lib/track.js';

	const systems = [
		{ id: 'windows', name: 'Windows', needs: '10 or newer' },
		{ id: 'mac', name: 'Mac', needs: 'with an Apple chip' },
		{ id: 'linux', name: 'Linux', needs: 'Fedora, Ubuntu and others' },
		{ id: 'iphone', name: 'iPhone', needs: 'early test version' }
	];
</script>

<div class="field">
	<footer>
		{#if page.route.id !== '/download'}
			<img src={logo} alt="" width="150" height="150" />
			<div>
				<h2>Get Hubbub</h2>
				<p class="free">Free and open source on computers, and free to test on iPhone.</p>
				<a class="button" href="/download/" onclick={() => track('get-it', { from: 'bottom' })}>
					Download Hubbub
				</a>
			</div>
			<ul>
				{#each systems as { id, name, needs } (id)}
					<li><a href="/download/#{id}">{name}</a> {needs}</li>
				{/each}
			</ul>
		{/if}
		<nav aria-label="More pages">
			{#each pages.slice(1) as { path, name } (path)}
				<a href={path}>{name}</a>
			{/each}
		</nav>
		<p class="small">
			Hubbub for computers is open source.
			<a href={code} onclick={() => track('github', { from: 'bottom' })}>See the code on GitHub</a>.
			Twitch is a trademark of Twitch Interactive, Inc.
		</p>
	</footer>
</div>

<style>
	.field {
		background: var(--mint);
	}

	footer {
		display: grid;
		grid-template-columns: auto 1fr auto;
		align-items: center;
		gap: 2rem clamp(1.5rem, 4vw, 4rem);
		width: 100%;
		max-width: calc(var(--wide) + 2 * var(--edge));
		margin-inline: auto;
		padding: clamp(4rem, 9vw, 8rem) var(--edge) 2rem;
	}

	footer h2 {
		margin-bottom: 0.6rem;
	}
	.free {
		max-width: 24rem;
		margin-bottom: 1.2rem;
	}
	ul {
		display: grid;
		gap: 0.9rem;
		margin: 0;
		padding: 0;
		font-size: 1.12rem;
		list-style: none;
	}
	li a {
		font-weight: 600;
	}

	.small {
		grid-column: 1 / -1;
		font-size: 0.88rem;
	}

	nav {
		display: flex;
		flex-wrap: wrap;
		grid-column: 1 / -1;
		gap: 0.5rem 2rem;
		margin-top: 3rem;
	}
	@media (max-width: 60rem) {
		footer {
			grid-template-columns: auto 1fr;
		}
		ul {
			grid-column: 1 / -1;
		}
	}
	@media (max-width: 36rem) {
		footer {
			grid-template-columns: 1fr;
		}
	}
</style>
