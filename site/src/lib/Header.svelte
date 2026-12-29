<script lang="ts">
	import logo from '#lib/assets/favicon.svg';
	import { code } from '#lib/site.js';
	import { track } from '#lib/track.js';
</script>

<header>
	<a class="brand" href="/"><img src={logo} alt="" width="44" height="44" />Hubbub</a>
	<nav aria-label="Main">
		<a href="/#moderating">Moderating</a>
		<a href="/#questions">Questions</a>
		<a href="/twitch-chat-iphone/">iPhone</a>
		<a href="/download/" onclick={() => track('get-it', { from: 'top' })}>Get it</a>
		<a class="code" href={code} onclick={() => track('github', { from: 'top' })}>GitHub</a>
	</nav>
</header>

<style>
	header {
		width: 100%;
		max-width: calc(var(--wide) + 2 * var(--edge));
		margin-inline: auto;
		padding-inline: var(--edge);
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 0.5rem 2rem;
		padding-block: 1.25rem;
	}

	.brand {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		font-size: 1.4rem;
		font-weight: 700;
		letter-spacing: -0.02em;
		text-decoration: none;
	}

	nav {
		display: flex;
		flex-wrap: wrap;
		gap: 0 1.5rem;
	}

	nav a {
		padding-block: 0.4rem;
		text-decoration: none;
		white-space: nowrap;
	}

	nav a:hover {
		text-decoration: underline;
	}

	@media (max-width: 36rem) {
		nav {
			column-gap: 1rem;
		}
		/* Room for one line. The link is at the bottom of the page too. */
		.code {
			display: none;
		}
	}
</style>
