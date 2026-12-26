const home = 'https://hubbub.chat';

/** Where this copy of the site is served, without a slash at the end. */
export const origin = __ORIGIN__ || home;

/** Search engines may only list the real site, not a copy at a test address. */
export const listed = origin === home;

/** Where the code is. */
export const code = 'https://github.com/Sebbev/hubbub';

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
