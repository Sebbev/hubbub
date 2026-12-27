<script lang="ts">
	import type { Snippet } from 'svelte';

	let { title, children }: { title: string; children: Snippet } = $props();
</script>

<main>
	<article>
		<h1>{title}</h1>
		{@render children()}
	</article>
</main>

<style>
	main {
		max-width: calc(var(--wide) + 2 * var(--edge));
		margin-inline: auto;
		padding: clamp(1.5rem, 4vw, 3.5rem) var(--edge) clamp(4rem, 9vw, 8rem);
	}
	h1 {
		max-width: 15ch;
		margin-bottom: 2.5rem;
		font-size: clamp(2.6rem, 6.5vw, 5.4rem);
	}
	article > :global(p),
	article > :global(:is(ul, ol)) {
		max-width: 42rem;
		margin-block: 0 1.1rem;
	}
	article > :global(p:first-of-type) {
		font-size: 1.3rem;
		line-height: 1.45;
	}
	article > :global(h2) {
		max-width: 22ch;
		margin-block: 3.5rem 1.1rem;
		font-size: clamp(1.7rem, 3vw, 2.4rem);
	}
	article > :global(h3) {
		margin-block: 2rem 0.6rem;
		font-size: 1.25rem;
	}
	article > :global(:is(ul, ol)) {
		padding-left: 1.2rem;
	}
	article > :global(picture) {
		display: block;
		max-width: 52rem;
		margin-block: 1.8rem;
	}
	article > :global(picture img) {
		width: 100%;
		height: auto;
		border-radius: 0.6rem;
	}
	article :global(li) {
		margin-bottom: 0.4rem;
	}
	article > :global(.table) {
		max-width: 52rem;
		margin-block: 1.5rem;
		overflow-x: auto;
	}
	article :global(table) {
		width: 100%;
		border-collapse: collapse;
		text-align: left;
	}
	article :global(:is(th, td)) {
		padding: 0.6rem 1.2rem 0.6rem 0;
		border-bottom: 2px solid rgb(27 29 37 / 0.16);
		vertical-align: top;
	}
	article :global(thead th) {
		border-bottom-color: var(--ink);
	}
	article :global(tbody th) {
		font-weight: 600;
	}
</style>
