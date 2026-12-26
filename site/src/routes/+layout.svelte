<script lang="ts">
	import '@fontsource-variable/familjen-grotesk/wght.css';
	import '../app.css';
	import font from '@fontsource-variable/familjen-grotesk/files/familjen-grotesk-latin-wght-normal.woff2?url';
	import { page } from '$app/state';
	import Footer from '#lib/Footer.svelte';
	import Header from '#lib/Header.svelte';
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
