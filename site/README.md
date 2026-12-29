# Hubbub's website

A few prerendered pages, made with SvelteKit.

    bun install
    bun run dev

`bun run build` writes plain files to `build/`, which any web host can serve.

The download buttons appear once `src/lib/site.ts` has the installers' addresses. The
pictures in `src/lib/assets` were taken with the stand-in for Twitch (see the main README).

The version on the download button changes by itself: publishing a release runs
`.github/workflows/site-version.yml`, which commits the new number to `main`. It fails if the
release lacks `HubbubSetup.exe`, `Hubbub.dmg`, `hubbub.rpm` or `hubbub.deb`. Add the file, then run it
again by hand.

To serve a copy at another address, build it with `ORIGIN=https://example.com`. Its link
previews then work, and it asks search engines to stay away.

The `Dockerfile` builds the site and serves it with Caddy on port 80, behind a proxy that
takes care of HTTPS. In Dokploy: build path `/site`, build type Dockerfile, context path `site`,
port 80, and `ORIGIN` in the environment for a copy.
