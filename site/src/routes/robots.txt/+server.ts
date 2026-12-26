import { origin } from '#lib/site.js';

export const prerender = true;

export function GET() {
	const text = origin
		? `User-agent: *\nAllow: /\n\nSitemap: ${origin}/sitemap.xml\n`
		: 'User-agent: *\nDisallow: /\n';
	return new Response(text, { headers: { 'Content-Type': 'text/plain' } });
}
