<script lang="ts">
	import Article from '#lib/Article.svelte';
	import Seo from '#lib/Seo.svelte';
	import { iphone } from '#lib/site.js';
	import { track } from '#lib/track.js';
</script>

<Seo
	title="Twitch chat on iPhone with 7TV, BTTV and FFZ | Hubbub"
	description="See 7TV, BetterTTV and FrankerFaceZ emotes in Twitch chat on your iPhone. What Hubbub's early test version can do, what it can't yet, and how to join."
/>

<Article title="Twitch chat on iPhone, with 7TV, BTTV and FFZ">
	<section>
		<div class="intro">
			<p>
				Twitch's own app only shows Twitch's emotes, so the rest of the chat is words like "Clap"
				and "catJAM". To see them as pictures on an iPhone, you need another app. We make one, and
				it's an early test version.
			</p>
			<p>
				<a
					class="button"
					href={iphone}
					onclick={() => track('download', { system: 'iphone', from: 'iphone' })}
				>
					Try Hubbub on iPhone
				</a>
			</p>
			<p>It needs iOS 26 or newer. Anyone can join, and testing is free.</p>

			<h2>Emotes, and moving ones too</h2>
			<p>
				Hubbub shows emotes from 7TV, BetterTTV, FrankerFaceZ and Twitch, and the animated ones
				move. To send one, open the emote menu, where the ones you used last come first. Or type
				<kbd>:</kbd> and a part of its name. If you don't want one of the three services, turn it off.
			</p>
		</div>
		<enhanced:img
			src="#lib/assets/iphone-chat.webp"
			alt="A busy Twitch chat in Hubbub on an iPhone, with emotes and a mention marked in yellow"
			sizes="17rem"
			fetchpriority="high"
		/>
	</section>
	<section class="pair">
		<div>
			<h2>All your channels in one list</h2>
			<p>
				The list shows the newest message in each chat, a dot when there is something new, and how
				many times you were mentioned. Tap a channel to open it. To switch, tap its name at the top.
			</p>
			<p>
				Messages with your name, or words you choose, are marked. They are also gathered from all
				your channels in one tab. Hold a message to reply to it.
			</p>

			<h2>See who is live, and watch</h2>
			<p>
				One tab has the channels you follow that are live, and the popular ones, with a picture of
				each stream. The stream plays in Twitch's own player above the chat, or beside it when you
				turn the phone. Hide it if you only want the chat.
			</p>
			<p>
				The chat can wait for the stream, so nobody gives away what happens next. Twitch's ads play
				as usual. Sign in to the player and your Turbo and subs count.
			</p>
		</div>
		<div class="phones">
			<enhanced:img
				src="#lib/assets/iphone-channels.webp"
				alt="The list of channels, with the newest message in each, and marks for mentions and new messages"
				sizes="(max-width: 60rem) 44vw, 15rem"
				loading="lazy"
			/>
			<enhanced:img
				src="#lib/assets/iphone-live.webp"
				alt="The Live tab, with a picture, title and viewers for each followed channel"
				sizes="(max-width: 60rem) 44vw, 15rem"
				loading="lazy"
			/>
		</div>
	</section>
	<section>
		<div>
			<h2>Moderate from your phone</h2>
			<p>
				Hold a message to delete it, or to time out or ban who wrote it. You can undo timeouts and
				bans. Slow mode, followers-only and the other chat modes work as
				<a href="/twitch-mod-commands/">commands you type</a>. Turn on moderating once in Settings,
				and approve it on Twitch's page.
			</p>
			<p>
				You can also hide people and words for yourself, in every chat. To report someone, Hubbub
				opens Twitch's own report page.
			</p>

			<h2>What it can't do yet</h2>
			<ul>
				<li>Send notifications. It only collects mentions while it's running.</li>
				<li>Search in old messages. The last ones are there when you open a chat.</li>
				<li>Show two chats at once.</li>
				<li>Show whispers you get, though you can send them.</li>
			</ul>
			<p>
				It's made for iPhone, and in English only. <a href="/">Hubbub for computers</a> does more:
				it has
				<a href="/multiple-twitch-chats/">chats side by side</a>,
				<a href="/twitch-mention-notifications/">notifications</a>,
				<a href="/twitch-chat-logs/">search in old messages</a> and
				<a href="/twitch-moderation-shortcuts/">moderating with single keys</a>.
			</p>
		</div>
		<enhanced:img
			src="#lib/assets/iphone-moderate.webp"
			alt="The menu on a held message: reply, copy, hide, report, delete, time out and ban"
			sizes="17rem"
			loading="lazy"
		/>
	</section>
	<h2>Do I have to sign in?</h2>
	<p>
		Not to read chats or watch. You sign in to write, to moderate and to see who is live. That
		happens on Twitch's own page, so Hubbub never sees your password. The
		<a href="/privacy/#iphone">privacy page</a> says what stays on your phone.
	</p>

	<h2>How to join the test</h2>
	<ol>
		<li>Get TestFlight from the App Store. It is Apple's own app for trying apps early.</li>
		<li>
			Open <a
				href={iphone}
				onclick={() => track('download', { system: 'iphone', from: 'iphone-steps' })}
			>
				the page for Hubbub's test
			</a> on your iPhone and accept.
		</li>
		<li>Press Install.</li>
	</ol>
	<p>
		New versions come through TestFlight. Each one stops working after 90 days, which is Apple's
		rule, so keep it updated.
	</p>
	<p>
		If something is missing or breaks, tell us through TestFlight, or
		<a href="/support/">write to us</a>.
	</p>
</Article>

<style>
	section {
		display: grid;
		grid-template-columns: minmax(0, 42rem) 17rem;
		justify-content: space-between;
		align-items: center;
		gap: 2rem 4rem;
	}
	section + section {
		margin-top: 5rem;
	}
	.pair {
		grid-template-columns: minmax(0, 34rem) 32rem;
	}
	.phones {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 2rem;
	}
	section :global(img) {
		display: block;
		width: 100%;
		height: auto;
		border-radius: 2.2rem;
	}
	section :is(p, ul) {
		margin-block: 0 1.1rem;
	}
	section ul {
		padding-left: 1.2rem;
	}
	h2 {
		max-width: 22ch;
		margin-block: 3rem 1.1rem;
		font-size: clamp(1.7rem, 3vw, 2.4rem);
	}
	section h2:first-child {
		margin-top: 0;
	}
	.intro p:first-child {
		font-size: 1.3rem;
		line-height: 1.45;
	}
	/* The article makes its first paragraph large, but here that one comes after the pictures. */
	section ~ p:first-of-type {
		font-size: inherit;
		line-height: inherit;
	}
	/* Room for the first phone beside the heading. */
	@media (min-width: 72.01rem) {
		.intro + :global(picture) {
			align-self: start;
			margin-top: -17rem;
		}
	}
	@media (max-width: 72rem) {
		.pair {
			grid-template-columns: minmax(0, 42rem);
			justify-content: start;
		}
		.phones {
			max-width: 34rem;
		}
	}
	@media (max-width: 52rem) {
		section {
			grid-template-columns: minmax(0, 1fr);
		}
		section > :global(picture) {
			max-width: 17rem;
		}
		.phones {
			gap: 1rem;
		}
		.phones :global(img) {
			border-radius: 1.2rem;
		}
	}
</style>
