# Hubbub's website

A few prerendered pages, made with SvelteKit.

    bun install
    bun run dev

`bun run build` writes plain files to `build/`, which any web host can serve.

The download buttons appear once `src/lib/site.ts` has the installers' addresses. The
pictures in `src/lib/assets` were taken with the stand-in for Twitch (see the main README).

The site's address is `origin` in the same file. Set to `null`, every page asks search
engines to stay away, and the sitemap is empty.

The `Dockerfile` builds the site and serves it with Caddy on port 80, behind a proxy that
takes care of HTTPS. In Dokploy: build path `/site`, build type Dockerfile, port 80.
