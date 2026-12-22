# Stadtsimulation für den Raspberry Pi 3 (1 GB RAM) – läuft aber auch auf Pi 4/5 und x86-64.
# Simulation und Webserver sind ein einzelnes Rust-Programm; die Webseite (client/)
# und die Modelle bleiben unverändert.
ARG NODE_IMAGE=node:22-alpine
ARG RUST_IMAGE=rust:1-slim-bookworm
ARG RUNTIME_IMAGE=debian:bookworm-slim

# Stufe 1: Modelle aus den Kenney-ZIPs auspacken und three.js bereitstellen
FROM ${NODE_IMAGE} AS assets
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --omit=dev --no-audit --no-fund
COPY Assets ./Assets
COPY scripts/prepare-assets.mjs ./scripts/prepare-assets.mjs
RUN node scripts/prepare-assets.mjs

# Stufe 2: Rust-Programm bauen (erst die Abhängigkeiten, damit sie im Cache bleiben)
FROM ${RUST_IMAGE} AS rust
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
 && cargo build --release --locked && rm -rf src
COPY src ./src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

# Stufe 3: schlankes Laufzeit-Image
FROM ${RUNTIME_IMAGE}
# tzdata für TZ=Europe/Berlin (Exportzeit in lokaler Uhrzeit)
RUN apt-get update \
 && apt-get install -y --no-install-recommends tzdata \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --no-create-home --shell /usr/sbin/nologin stadt
# Der Server startet als root, macht /data beschreibbar und läuft dann als „stadt“.
# Im Container lauscht er auf allen Adressen; wer ihn erreicht, regelt die
# Port-Freigabe in docker-compose.yml (ADRESSE in .env, z. B. 127.0.0.1 am PC).
ENV PORT=8080 \
    ADRESSE=0.0.0.0 \
    DATEN_VERZEICHNIS=/data \
    WEB_VERZEICHNIS=/app \
    LAUFZEIT_BENUTZER=stadt
WORKDIR /app
COPY --from=assets /app/build ./build
COPY client ./client
COPY --from=rust /app/target/release/citysimulation /usr/local/bin/citysimulation
RUN mkdir -p /data && chown stadt:stadt /data
VOLUME ["/data"]
EXPOSE 8080
HEALTHCHECK --interval=60s --timeout=5s --start-period=30s --retries=3 \
  CMD ["citysimulation", "--healthcheck"]
STOPSIGNAL SIGTERM
CMD ["citysimulation"]
