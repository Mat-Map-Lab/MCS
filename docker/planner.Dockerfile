# The web planner as a container image: MCS's PLAN screen in a browser, served by mcs-serve
# (crates/mcs-serve). Built from the repository root:
#
#   docker build -f docker/planner.Dockerfile -t mcs-planner .
#   docker run --rm -p 8080:8080 mcs-planner          # then open http://localhost:8080/
#
# Released images: ghcr.io/mat-map-lab/mcs-planner (.github/workflows/planner-image.yml).
#
# The image holds only MCS's own programs and files (FROM scratch): mcs-serve, statically linked
# with musl (its MIT notice: /licenses/musl-COPYRIGHT), the planner build, LICENSE and
# THIRD-PARTY-NOTICES.txt (/srv). No OS, no shell, no third-party program (user decision: nothing
# whose source we'd have to host). The build stage's tools are not in the image.

# ---------------------------------------------------------------- build (not in the image)
FROM node:lts-bookworm-slim AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl gcc libc6-dev \
 && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable \
 && rustup target add wasm32-unknown-unknown x86_64-unknown-linux-musl

WORKDIR /src
# Dependencies first, so a code change doesn't download them again.
COPY package.json package-lock.json ./
# npm ci runs the "prepare" script (it does nothing here, outside a git checkout).
COPY scripts/install-hooks.mjs scripts/
RUN npm ci
COPY . .
# Its paths are relative: served at the root here, at /MCS/plan/ on the Pages site.
RUN npm run build:web
RUN cargo build -q --locked --release -p mcs-serve --target x86_64-unknown-linux-musl

# ---------------------------------------------------------------- the image
FROM scratch
ARG VERSION=dev
LABEL org.opencontainers.image.title="MCS web planner" \
      org.opencontainers.image.description="Plan ArduPilot / PX4 missions, fences and rally points in a browser (MCS's PLAN screen)" \
      org.opencontainers.image.source="https://github.com/Mat-Map-Lab/MCS" \
      org.opencontainers.image.url="https://mat-map-lab.github.io/MCS/guide/web-planner" \
      org.opencontainers.image.licenses="GPL-3.0-or-later" \
      org.opencontainers.image.version="${VERSION}"
COPY --from=build /src/target/x86_64-unknown-linux-musl/release/mcs-serve /mcs-serve
COPY --from=build /src/dist-web /srv
COPY --from=build /src/licenses/musl/COPYRIGHT /licenses/musl-COPYRIGHT
# Any non-root user (there is no /etc/passwd: a number).
USER 65532:65532
EXPOSE 8080
# mcs-serve is PID 1 and has no signal handler (std only), so it would ignore SIGTERM and
# `docker stop` would wait 10 s; it keeps no state, so stopping it at once loses nothing.
STOPSIGNAL SIGKILL
ENTRYPOINT ["/mcs-serve"]
