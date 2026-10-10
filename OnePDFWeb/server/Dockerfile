# OnePDF's server. The same toolchain and runtime images as TensorActivity
# Base's services (/var/TensorActivity/deploy/Dockerfile), so one pull serves
# both and the two are built alike.

FROM rust:1.94-slim-bookworm AS build
WORKDIR /src

# Dependencies first, in a layer of their own: they change rarely, and
# compiling them is most of the build.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
 && cargo build --release --locked \
 && rm -rf src

COPY migrations migrations
COPY src src
RUN touch src/*.rs && cargo build --release --locked


FROM debian:bookworm-slim AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10002 --no-create-home --shell /usr/sbin/nologin onepdf \
 # Owned here so the named volumes mounted over them start out owned by the
 # server's user: Docker copies a mount point's ownership into a new volume.
 && mkdir -p /data /run/onepdf /run/onepdf-key \
 && chown 10002:10002 /data /run/onepdf /run/onepdf-key

COPY --from=build /src/target/release/onepdf-server /usr/local/bin/onepdf-server
USER 10002
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/onepdf-server"]
