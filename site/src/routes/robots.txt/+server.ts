import { listed, origin } from '#lib/site.js';

export const prerender = true;

export function GET() {
	// A copy must stay readable, or search engines never see its noindex tag.
	const sitemap = listed ? `\nSitemap: ${origin}/sitemap.xml\n` : '';
	const text = `User-agent: *\nAllow: /\n${sitemap}`;
	return new Response(text, { headers: { 'Content-Type': 'text/plain' } });
}
