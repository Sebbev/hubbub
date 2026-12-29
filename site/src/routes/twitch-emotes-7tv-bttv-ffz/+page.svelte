<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
</script>

<Seo
	title="7TV, BTTV and FFZ emotes without a browser extension | Hubbub"
	description="Why some Twitch emotes only show up as words, how to see 7TV, BetterTTV and FrankerFaceZ emotes on your computer, and how to find and write them quickly."
/>

<Article title="See 7TV, BTTV and FFZ emotes in Twitch chat">
	<p>
		If people in chat keep writing words like "catJAM", they are probably sending emotes that you
		can't see. Those come from 7TV, BetterTTV (BTTV) or FrankerFaceZ (FFZ), not from Twitch, so
		Twitch's own chat shows only their names.
	</p>

	<h2>Two ways to see them</h2>
	<ul>
		<li>
			<b>A browser extension.</b> Good if you watch in the browser. There is one each from
			<a href="https://7tv.app/">7TV</a>, <a href="https://betterttv.com/">BetterTTV</a> and
			<a href="https://www.frankerfacez.com/">FrankerFaceZ</a>. BetterTTV and FrankerFaceZ can show
			7TV's emotes too, but you may have to turn that on. In FrankerFaceZ it's an add-on.
		</li>
		<li>
			<b>A chat app.</b> It shows the emotes by itself, with nothing to add to your browser. Hubbub
			does, and so do <a href="/chatterino-alternative/">Chatterino and Chatty</a>.
		</li>
	</ul>

	<h2>See them in Hubbub</h2>
	<ol>
		<li><a href="/download/">Download Hubbub</a> for Windows, Mac or Linux.</li>
		<li>Open a channel. You don't have to sign in to read.</li>
	</ol>
	<p>
		That's all. The emotes that work everywhere are there, and so are the channel's own. Moving
		emotes move, and 7TV's overlays go on top of the emote before them, as they should.
		FrankerFaceZ's effects work too, such as <b>ffzW</b>, which makes the emote before it wide.
	</p>

	<h2>Find an emote and write it</h2>
	<p>
		Sign in to write. Then press the smiley beside the text box, or <kbd>Ctrl</kbd> <kbd>E</kbd>, or
		<kbd>⌘</kbd> <kbd>E</kbd> on a Mac. The menu has a tab each for Twitch, 7TV, BTTV and FFZ, and the
		ones you used last are at the top. Write part of a name to search all of them.
	</p>
	<enhanced:img
		src="../../lib/assets/emotes.png"
		sizes="(max-width: 60rem) 92vw, 52rem"
		alt="A chat with emotes in it, and the emote menu open with a search for cat, which finds four rows of emotes"
		loading="lazy"
	/>
	<p>
		You can also stay on the keyboard. Write <b>:</b> and at least two letters, and Hubbub suggests
		emotes. Or write the start of a name and press <kbd>Tab</kbd>.
	</p>
	<p>
		Others only see the picture if they have an extension or an app that shows it. To everyone else,
		your emote is a word.
	</p>

	<h2>Still only a word?</h2>
	<ul>
		<li>
			<b>Look at capital letters.</b> "catJAM" is an emote, but "catjam" is just a word.
		</li>
		<li>
			<b>The channel may not have it.</b> Apart from the ones that work everywhere, each streamer chooses
			which emotes to add. One that works in one chat can be a word in the next.
		</li>
		<li>
			<b>It needs space around it.</b> With a full stop or a comma right after it, it's no longer the
			same word.
		</li>
		<li>
			<b>It may be new.</b> If the streamer just added it, open the chat's options (the three dots at
			the top of the chat) and press "Reload emotes".
		</li>
		<li>
			<b>It may be turned off.</b> See that 7TV, BetterTTV and FrankerFaceZ are on under Settings, Appearance.
		</li>
	</ul>

	<h2>Too much going on?</h2>
	<p>
		Under Settings, Appearance, you can make emotes smaller or bigger, and choose whether they move
		always, only when you point at them, or never. You can also turn off 7TV, BTTV or FFZ on its
		own.
	</p>

	<p>
		On a phone? Read about <a href="/twitch-chat-iphone/">Twitch chat on iPhone</a>, with the same
		emotes.
	</p>
</Article>
