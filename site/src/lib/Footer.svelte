<script lang="ts">
	import logo from '#lib/assets/favicon.svg';
	import { code, downloads, pages } from '#lib/site.js';
	import { track } from '#lib/track.js';

	const out = downloads.windows || downloads.mac || downloads.linux;
</script>

<div class="field">
	<footer id="get">
		<img src={logo} alt="" width="150" height="150" />
		<div>
			{#if out}
				<h2>Get Hubbub</h2>
				<div class="buttons">
					{#if downloads.windows}<a
							class="button"
							href={downloads.windows}
							onclick={() => track('download', { system: 'windows' })}
						>
							Download for Windows
						</a>{/if}
					{#if downloads.mac}<a
							class="button"
							href={downloads.mac}
							onclick={() => track('download', { system: 'mac' })}
						>
							Download for Mac
						</a>{/if}
					{#if downloads.linux}<a
							class="button"
							href={downloads.linux}
							onclick={() => track('download', { system: 'linux' })}
						>
							Download for Linux
						</a>{/if}
				</div>
				{#if downloads.windows}
					<p>
						For 64-bit Windows 10 and newer. Windows may warn that it doesn't know the installer.
						Choose More info, then Run anyway.
					</p>
				{/if}
				{#if downloads.mac}
					<p>
						For Macs with an Apple chip (M1 or newer) and macOS 12 or newer. It doesn't run on Intel
						Macs.
					</p>
				{:else}
					<p>A Mac version is on its way.</p>
				{/if}
				{#if !downloads.linux}
					<p>Linux will probably follow at some point.</p>
				{/if}
			{:else}
				<h2>Almost ready</h2>
				<p>
					Hubbub isn't out yet. The downloads for Windows and Mac will be right here. Linux will
					probably follow at some point.
				</p>
			{/if}
		</div>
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

	.buttons {
		display: flex;
		flex-wrap: wrap;
		gap: 0.8rem;
		margin-bottom: 1rem;
	}

	.buttons ~ p + p {
		margin-top: 0.6rem;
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
