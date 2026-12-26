/**
 * The site's address without a slash at the end, such as `https://example.com`.
 * Until it is set, search engines are asked to stay away, so that a test
 * address never ends up in their results.
 */
export const origin: string | null = null;

/** Put the address of each installer here once it is published. */
export const downloads: {
	windows: string | null;
	mac: string | null;
	linux: string | null;
} = {
	windows: null,
	mac: null,
	linux: null
};

/** Every page, for the sitemap and the links at the bottom. */
export const pages = [
	{ path: '/', name: 'Hubbub' },
	{ path: '/multiple-twitch-chats/', name: 'Several Twitch chats at once' },
	{ path: '/twitch-moderation-shortcuts/', name: 'Moderation shortcuts' },
	{ path: '/chatterino-alternative/', name: 'Hubbub and Chatterino' },
	{ path: '/privacy/', name: 'Privacy' }
];
