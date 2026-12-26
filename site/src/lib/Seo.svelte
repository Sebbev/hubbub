<script lang="ts">
	import { page } from '$app/state';
	import { downloads, origin } from '#lib/site.js';

	type Props = { title: string; description: string; app?: boolean };
	let { title, description, app = false }: Props = $props();

	const url = $derived(origin && origin + page.url.pathname);
	const facts = $derived({
		'@context': 'https://schema.org',
		'@type': 'SoftwareApplication',
		name: 'Hubbub',
		description,
		applicationCategory: 'CommunicationApplication',
		operatingSystem: 'Windows, macOS',
		...(url && { url, image: `${origin}/og.png` }),
		...(downloads.windows && { downloadUrl: downloads.windows })
	});
	// "<" could otherwise end the script early.
	const json = $derived(JSON.stringify(facts).replaceAll('<', '\\u003c'));
</script>

<svelte:head>
	<title>{title}</title>
	<meta name="description" content={description} />
	<meta property="og:site_name" content="Hubbub" />
	<meta property="og:type" content="website" />
	<meta property="og:title" content={title} />
	<meta property="og:description" content={description} />
	{#if url}
		<link rel="canonical" href={url} />
		<meta property="og:url" content={url} />
		<meta property="og:image" content="{origin}/og.png" />
		<meta property="og:image:width" content="1200" />
		<meta property="og:image:height" content="630" />
		<meta property="og:image:alt" content="Hubbub, all your Twitch chats side by side" />
		<meta name="twitter:card" content="summary_large_image" />
	{:else}
		<meta name="robots" content="noindex" />
	{/if}
	{#if app}
		<!-- eslint-disable-next-line svelte/no-at-html-tags -->
		{@html `<script type="application/ld+json">${json}</` + 'script>'}
	{/if}
</svelte:head>
