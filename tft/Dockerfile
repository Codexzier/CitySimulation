# TFT-Anzeige der Stadtsimulation für den 3,5-Zoll-TFT (MPI3508) am Raspberry Pi.
# Wird über docker-compose.yml im Hauptordner gebaut (Profil „tft“).
ARG RUST_IMAGE=rust:1-slim-bookworm
ARG RUNTIME_IMAGE=debian:bookworm-slim

# Stufe 1: bauen (erst die Abhängigkeiten, damit sie im Cache bleiben)
FROM ${RUST_IMAGE} AS rust
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
 && cargo build --release --locked && rm -rf src
COPY src ./src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

# Stufe 2: schlankes Laufzeit-Image (nur das Programm, etwa 1 MB)
FROM ${RUNTIME_IMAGE}
COPY --from=rust /app/target/release/tft-anzeige /usr/local/bin/tft-anzeige
ENV TFT_SERVER=http://stadt:8080
STOPSIGNAL SIGTERM
CMD ["tft-anzeige"]
