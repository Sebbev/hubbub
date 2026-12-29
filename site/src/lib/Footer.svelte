<script lang="ts">
	import { page } from '$app/state';
	import logo from '#lib/assets/favicon.svg';
	import { code, pages } from '#lib/site.js';
	import { track } from '#lib/track.js';
</script>

<div class="field">
	<footer>
		{#if page.route.id !== '/download'}
			<img src={logo} alt="" width="150" height="150" />
			<div>
				<h2>Get Hubbub</h2>
				<a class="button" href="/download/" onclick={() => track('get-it', { from: 'bottom' })}>
					Download Hubbub
				</a>
			</div>
		{/if}
		<nav aria-label="More pages">
			{#each pages.slice(1) as { path, name } (path)}
				<a href={path}>{name}</a>
			{/each}
		</nav>
		<p class="small">
			Hubbub is open source.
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
		grid-template-columns: auto 1fr;
		align-items: center;
		gap: 2rem clamp(1.5rem, 4vw, 4rem);
		width: 100%;
		max-width: calc(var(--wide) + 2 * var(--edge));
		margin-inline: auto;
		padding: clamp(4rem, 9vw, 8rem) var(--edge) 2rem;
	}

	footer h2 {
		margin-bottom: 1rem;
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
	@media (max-width: 36rem) {
		footer {
			grid-template-columns: 1fr;
		}
	}
</style>
