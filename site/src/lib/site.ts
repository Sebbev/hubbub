const home = 'https://hubbub.chat';

/** Where this copy of the site is served, without a slash at the end. */
export const origin = __ORIGIN__ || home;

/** Search engines may only list the real site, not a copy at a test address. */
export const listed = origin === home;

/** Where the code is. */
export const code = 'https://github.com/Sebbev/hubbub';

/** Where people can write to us. */
export const support = 'support@hubbub.chat';

/** The newest release. A workflow changes this when one is published, so keep it on one line. */
export const version = '0.6.0';

/** Put the address of each installer here once it is published. These always give the newest. */
export const downloads: {
	windows: string | null;
	mac: string | null;
	fedora: string | null;
} = {
	windows: 'https://github.com/Sebbev/hubbub/releases/latest/download/HubbubSetup.exe',
	mac: 'https://github.com/Sebbev/hubbub/releases/latest/download/Hubbub.dmg',
	fedora: 'https://github.com/Sebbev/hubbub/releases/latest/download/hubbub.rpm'
};

/** The versions of Fedora it was tested on. */
export const fedoraVersions = '44 and 45';

/** How to install the Fedora download, from the folder it is in. */
export const fedoraInstall = 'sudo dnf install ./hubbub.rpm';

/** Where anyone can join the test of the iPhone app. */
export const iphone = 'https://testflight.apple.com/join/F5eeq5XJ';

/** What it can be downloaded for, as the texts put it. */
export const systems = 'Windows, Mac and Fedora Linux';

/** Every page, for the sitemap and the links at the bottom. */
export const pages = [
	{ path: '/', name: 'Hubbub' },
	{ path: '/multiple-twitch-chats/', name: 'Several Twitch chats at once' },
	{ path: '/twitch-mention-notifications/', name: 'Mention notifications' },
	{ path: '/twitch-chat-logs/', name: 'Finding old messages' },
	{ path: '/twitch-mod-commands/', name: 'Twitch mod commands' },
	{ path: '/twitch-moderation-shortcuts/', name: 'Moderation shortcuts' },
	{ path: '/chatterino-alternative/', name: 'Hubbub, Chatterino and Chatty' },
	{ path: '/support/', name: 'Support' },
	{ path: '/privacy/', name: 'Privacy' }
];
