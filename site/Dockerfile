FROM oven/bun:1.4 AS build
WORKDIR /site
COPY package.json bun.lock .npmrc ./
RUN bun install --frozen-lockfile
COPY . .
ARG ORIGIN
RUN bun run build

FROM caddy:2-alpine
COPY Caddyfile /etc/caddy/Caddyfile
COPY --from=build /site/build /srv
EXPOSE 80
