<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
	import { code, downloads, flatpak, guide, iphone, linux, version } from '#lib/site.js';
	import { track } from '#lib/track.js';

	const count = (system: string) => track('download', { system, from: 'download' });
</script>

<Seo
	title="Download Hubbub for Windows, Mac and Linux"
	description="Download Hubbub, the free Twitch chat app, for Windows, Mac, Fedora or Ubuntu, or try the iPhone test version. What it needs and how to install it."
/>

<Article title="Download Hubbub">
	<p>
		Hubbub is free, and the newest version is {version}. Pick your system:
		<a href="#windows">Windows</a>, <a href="#mac">Mac</a>, <a href="#linux">Linux</a> or
		<a href="#iphone">iPhone</a>.
	</p>
	<p>
		<a href="{code}/releases/latest" onclick={() => track('github', { from: 'download' })}>
			See what's new in {version}
		</a>.
	</p>

	<h2 id="windows">Windows</h2>
	<p>
		<a class="button" href={downloads.windows} onclick={() => count('windows')}>
			Download for Windows
		</a>
	</p>
	<p>It needs Windows 10 (version 1809) or newer, 64-bit. You don't have to be an administrator.</p>
	<ol>
		<li>Open <b>HubbubSetup.exe</b> when it has downloaded.</li>
		<li>
			Windows may warn that it doesn't know the installer, because it isn't signed yet. Choose <b>
				More info
			</b>, then <b>Run anyway</b>.
		</li>
	</ol>
	<p>
		When there is a new version, Hubbub tells you. Choose <b>Update</b>, and it closes, updates and
		opens again.
	</p>

	<h2 id="mac">Mac</h2>
	<p>
		<a class="button" href={downloads.mac} onclick={() => count('mac')}>Download for Mac</a>
	</p>
	<p>
		It needs a Mac with an Apple chip (M1 or newer) and macOS 12 or newer. It doesn't run on Intel
		Macs.
	</p>
	<ol>
		<li>Open <b>Hubbub.dmg</b> when it has downloaded.</li>
		<li>Drag Hubbub to Applications, and open it from there.</li>
	</ol>
	<p>
		Hubbub tells you when there is a new version. Download that one, quit Hubbub, drag the new one
		to Applications and choose <b>Replace</b>.
	</p>

	<h2 id="linux">Linux</h2>
	<p>
		There are downloads for Fedora and Ubuntu, and a Flatpak for other systems. All of them need a
		64-bit Intel or AMD computer.
	</p>
	{#each linux as { id, name, versions, file, install, note } (id)}
		<h3>{name} {versions}</h3>
		<p>
			<a class="button" href={file} onclick={() => count(id)}>Download for {name}</a>
		</p>
		<p>Then open a terminal in the folder you downloaded it to, and run:</p>
		<pre><code>{install}</code></pre>
		<p>{note}</p>
	{/each}
	<h3>Arch, openSUSE and other Linux systems</h3>
	<p>
		<a class="button" href={flatpak.file} onclick={() => count('flatpak')}>Download the Flatpak</a>
	</p>
	<p>Your system needs Flatpak. Open a terminal in the folder you downloaded it to, and run:</p>
	<pre><code>{flatpak.install}</code></pre>
	<p>
		If Flatpak asks to add Flathub, answer yes. It gets what Hubbub needs from there, so the first
		time can take a while.
	</p>
	<p>
		We have tried it on Fedora, Arch, openSUSE Tumbleweed and Ubuntu 26.04. On Ubuntu 24.04, use the
		Ubuntu download above instead, because the Flatpak has no tray icon or notifications there.
	</p>
	<p>
		Streamer mode can't see when OBS runs in the Flatpak, so you turn it on yourself. Is something
		not working on your system? <a href="/support/">Tell us</a>.
	</p>
	<p>
		You can also build Hubbub from the code. There is a
		<a href={guide} onclick={() => track('github', { from: 'build' })}>
			guide for building it on Arch, openSUSE and others
		</a>.
	</p>
	<h3>New versions on Linux</h3>
	<p>
		Hubbub tells you when there is a new version. Delete the old file, and download the new one from
		this page, so it gets the same name.
	</p>
	<p>
		Quit Hubbub, also from its tray icon, and then install the new version the same way. If it is
		still running, you keep using the old one until you quit it and start it again. Your settings
		and chat logs are kept.
	</p>

	<h2 id="iphone">iPhone</h2>
	<p>
		<a class="button" href={iphone} onclick={() => count('iphone')}>Try it on iPhone</a>
	</p>
	<p>
		This is an early test version, for iOS 26 or newer. You install it with TestFlight, Apple's own
		app for trying apps early, and new versions come through it too.
	</p>
	<p>
		<a href="/twitch-chat-iphone/">See what the iPhone version can do</a>, and what it can't yet.
	</p>

	<h2>Something not working?</h2>
	<p><a href="/support/">Write to us</a>, and say which system you have.</p>
</Article>

<style>
	b {
		font-weight: 600;
	}
	pre {
		width: fit-content;
		max-width: 100%;
		margin-block: 0 1.1rem;
		padding: 0.6rem 1rem;
		border-radius: 0.5rem;
		background: var(--ink);
		color: var(--cream);
		overflow-x: auto;
	}
</style>
