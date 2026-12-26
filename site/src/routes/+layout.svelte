<script lang="ts">
	import '@fontsource-variable/familjen-grotesk/wght.css';
	import '../app.css';
	import font from '@fontsource-variable/familjen-grotesk/files/familjen-grotesk-latin-wght-normal.woff2?url';
	import { page } from '$app/state';
	import Footer from '#lib/Footer.svelte';
	import Header from '#lib/Header.svelte';
	import { listed } from '#lib/site.js';
	import favicon from '#lib/assets/favicon.svg?no-inline';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
	const coral = $derived(page.route.id === '/twitch-moderation-shortcuts');
</script>

<svelte:head>
	<link rel="icon" href="/favicon.ico" sizes="48x48" />
	<link rel="icon" href={favicon} type="image/svg+xml" />
	<link rel="apple-touch-icon" href="/apple-touch-icon.png" />
	<link rel="preload" href={font} as="font" type="font/woff2" crossorigin="anonymous" />
	<meta name="theme-color" content={coral ? '#ff7a68' : '#6fdcbd'} />
	{#if listed}
		<!-- Counts visits without cookies. The privacy page says what it collects. -->
		<script
			defer
			src="https://analytics.hubbub.chat/script.js"
			data-website-id="af51ce51-77c9-41df-80ce-88b5ed4e4c12"
			data-domains="hubbub.chat"
			data-do-not-track="true"
		></script>
	{/if}
</svelte:head>

<div class={{ coral }}>
	<Header />
	{@render children()}
</div>
<Footer />

<style>
	.coral {
		background: var(--coral);
	}
</style>
