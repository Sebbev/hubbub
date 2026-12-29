const home = 'https://hubbub.chat';

/** Where this copy of the site is served, without a slash at the end. */
export const origin = __ORIGIN__ || home;

/** Search engines may only list the real site, not a copy at a test address. */
export const listed = origin === home;

/** Where the code is. */
export const code = 'https://github.com/Sebbev/hubbub';

/** How to build it on a Linux system without a download. */
export const guide = `${code}/blob/main/BUILD-LINUX.md`;

/** Where people can write to us. */
export const support = 'support@hubbub.chat';

/** The newest release. A workflow changes this when one is published, so keep it on one line. */
export const version = '0.6.1';

/** The installers in the newest release, whichever that is. */
export const downloads = {
	windows: 'https://github.com/Sebbev/hubbub/releases/latest/download/HubbubSetup.exe',
	mac: 'https://github.com/Sebbev/hubbub/releases/latest/download/Hubbub.dmg'
};

/** The Linux systems with a download, the versions it was tested on, how to install it, and
 * what to know when it does. */
export const linux = [
	{
		id: 'fedora',
		name: 'Fedora',
		versions: '44 and 45',
		file: 'https://github.com/Sebbev/hubbub/releases/latest/download/hubbub.rpm',
		install: 'sudo dnf install ./hubbub.rpm',
		note: 'It says "skipped OpenPGP checks", because the package isn\'t signed. It installs anyway.'
	},
	{
		id: 'ubuntu',
		name: 'Ubuntu',
		versions: '24.04, 26.04 and 26.10',
		file: 'https://github.com/Sebbev/hubbub/releases/latest/download/hubbub.deb',
		install: 'sudo apt install ./hubbub.deb',
		note: 'It lists the other packages it needs, and asks before it installs. This also works on Debian 13.'
	}
];

/** For the Linux systems that aren't in the list above. */
export const flatpak = {
	file: 'https://github.com/Sebbev/hubbub/releases/latest/download/hubbub.flatpak',
	install: 'flatpak install --user ./hubbub.flatpak'
};

/** Where anyone can join the test of the iPhone app. */
export const iphone = 'https://testflight.apple.com/join/F5eeq5XJ';

/** Every page, for the sitemap and the links at the bottom. */
export const pages = [
	{ path: '/', name: 'Hubbub' },
	{ path: '/download/', name: 'Download' },
	{ path: '/multiple-twitch-chats/', name: 'Several Twitch chats at once' },
	{ path: '/twitch-emotes-7tv-bttv-ffz/', name: '7TV, BTTV and FFZ emotes' },
	{ path: '/twitch-mention-notifications/', name: 'Mention notifications' },
	{ path: '/twitch-chat-logs/', name: 'Finding old messages' },
	{ path: '/twitch-mod-commands/', name: 'Twitch mod commands' },
	{ path: '/twitch-moderation-shortcuts/', name: 'Moderation shortcuts' },
	{ path: '/chatterino-alternative/', name: 'Hubbub, Chatterino and Chatty' },
	{ path: '/twitch-chat-iphone/', name: 'Twitch chat on iPhone' },
	{ path: '/support/', name: 'Support' },
	{ path: '/privacy/', name: 'Privacy' }
];
