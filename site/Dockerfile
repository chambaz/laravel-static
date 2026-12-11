# Builds the website, and serves it with Caddy. Build from the root of the repository,
# because the site depends on the crate: docker build -f site/Dockerfile .

FROM node:24-bookworm-slim AS css
WORKDIR /app/site
COPY site/package.json site/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY site/ ./
RUN npm run css

FROM rust:1-bookworm AS build
WORKDIR /app
COPY . .
COPY --from=css /app/site/public/css site/public/css
# The public URL of the site, for the sitemap, feeds and canonical links.
ARG APP_URL
# A debug build compiles much faster than a release build, and renders this site in about a second.
RUN cd site && cp .env.example .env \
    && APP_URL="${APP_URL:?Set APP_URL to the public URL of the site}" \
       cargo run --locked -p laravel-static-site -- site:build

FROM caddy:2-alpine
COPY site/Caddyfile /etc/caddy/Caddyfile
COPY --from=build /app/site/_site /srv
