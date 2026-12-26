import { listed, origin, pages } from '#lib/site.js';

export const prerender = true;

export function GET() {
	const urls = listed ? pages.map(({ path }) => `<url><loc>${origin}${path}</loc></url>`) : [];
	const xml = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${urls.join('')}</urlset>
`;
	return new Response(xml, { headers: { 'Content-Type': 'application/xml' } });
}
