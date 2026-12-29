<script lang="ts">
	import { page } from '$app/state';
	import { code, downloads, flatpak, linux, listed, origin, version } from '#lib/site.js';

	type Props = { title: string; description: string; app?: boolean };
	let { title, description, app = false }: Props = $props();

	const url = $derived(origin + page.url.pathname);
	const facts = $derived({
		'@context': 'https://schema.org',
		'@graph': [
			// Search engines take the name they show for the site from here.
			{ '@type': 'WebSite', name: 'Hubbub', url },
			{
				'@type': 'SoftwareApplication',
				name: 'Hubbub',
				description,
				applicationCategory: 'CommunicationApplication',
				operatingSystem: 'Windows, macOS, Fedora Linux, Ubuntu',
				softwareVersion: version,
				url,
				image: `${origin}/og.png`,
				sameAs: code,
				downloadUrl: [
					downloads.windows,
					downloads.mac,
					...linux.map(({ file }) => file),
					flatpak.file
				]
			}
		]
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
	<meta property="og:url" content={url} />
	<meta property="og:image" content="{origin}/og.png" />
	<meta property="og:image:width" content="1200" />
	<meta property="og:image:height" content="630" />
	<meta property="og:image:alt" content="Hubbub, Twitch chat that keeps up" />
	<meta name="twitter:card" content="summary_large_image" />
	{#if listed}
		<link rel="canonical" href={url} />
	{:else}
		<meta name="robots" content="noindex" />
	{/if}
	{#if app}
		<!-- eslint-disable-next-line svelte/no-at-html-tags -->
		{@html `<script type="application/ld+json">${json}</` + 'script>'}
	{/if}
</svelte:head>
