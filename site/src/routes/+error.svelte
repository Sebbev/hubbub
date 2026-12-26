<script lang="ts">
	import { page } from '$app/state';
	import Article from '#lib/Article.svelte';
</script>

<svelte:head><title>Page not found | Hubbub</title></svelte:head>

<Article title={page.status === 404 ? 'Nobody in this chat' : 'Something broke'}>
	{#if page.status === 404}
		<p>There is no page at this address. <a href="/">Go to the start page</a>.</p>
	{:else}
		<p>The page could not be shown. Reload it, or <a href="/">go to the start page</a>.</p>
	{/if}
</Article>
