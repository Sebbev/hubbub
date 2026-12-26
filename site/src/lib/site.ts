/**
 * The site's address without a slash at the end, used for the sitemap and links
 * from search engines. Set it to null to ask search engines to stay away.
 */
export const origin: string | null = 'https://hubbub.chat';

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
