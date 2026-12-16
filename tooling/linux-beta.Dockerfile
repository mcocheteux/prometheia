FROM node:22.23.2-bookworm-slim@sha256:48e4b67d85f87bd551df43704e24d252f56cc5f8e9718841aace50f19948f0f9 AS node
FROM rust:1.96.0-bookworm@sha256:5e2214abe154fe26e39f64488952e5c991eeed1d6d6da7cc8381ae83927f0cfc

COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules/ /usr/local/lib/node_modules/

RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
 && ln -s ../lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx \
 && rm -f /etc/apt/sources.list /etc/apt/sources.list.d/* \
 && printf '%s\n' \
   'deb [check-valid-until=no] https://snapshot.debian.org/archive/debian/20261210T000000Z/ bookworm main' \
   'deb [check-valid-until=no] https://snapshot.debian.org/archive/debian-security/20261210T000000Z/ bookworm-security main' \
   > /etc/apt/sources.list \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
   libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev libssl-dev libayatana-appindicator3-dev \
   patchelf unzip \
 && rm -rf /var/lib/apt/lists/*

WORKDIR /workspace
