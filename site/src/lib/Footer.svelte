<script lang="ts">
	import { page } from '$app/state';
	import logo from '#lib/assets/favicon.svg';
	import { code, downloads, iphone, linux, pages } from '#lib/site.js';
	import { track } from '#lib/track.js';

	const systems = [
		['windows', 'Windows', downloads.windows],
		['mac', 'Mac', downloads.mac],
		...linux.map(({ id, name, file }) => [id, name, file])
	];
</script>

<div class="field">
	<footer>
		{#if page.route.id !== '/download'}
			<img src={logo} alt="" width="150" height="150" />
			<div>
				<h2>Get Hubbub</h2>
				<div class="downloads">
					{#each systems as [id, name, file] (id)}
						<a
							class="button"
							href={file}
							aria-label="Download for {name}"
							onclick={() => track('download', { system: id })}
						>
							{name}
						</a>
					{/each}
					<a class="button" href={iphone} onclick={() => track('download', { system: 'iphone' })}>
						iPhone test version
					</a>
				</div>
				<p><a href="/download/">What Hubbub needs, and how to install it</a></p>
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

	.downloads {
		display: flex;
		flex-wrap: wrap;
		gap: 0.7rem;
		margin-bottom: 1.2rem;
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
