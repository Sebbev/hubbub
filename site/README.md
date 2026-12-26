# Hubbub's website

A few prerendered pages, made with SvelteKit.

    bun install
    bun run dev

`bun run build` writes plain files to `build/`, which any web host can serve.

The download buttons appear once `src/lib/site.ts` has the installers' addresses. The
pictures in `src/lib/assets` were taken with the stand-in for Twitch (see the main README).

Set `origin` in the same file once the site has an address. Until then every page asks
search engines to stay away, and the sitemap is empty.
