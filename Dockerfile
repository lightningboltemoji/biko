# biko-server as one static binary in an empty image (no shell, no libc).
# The web app is embedded at build time, so build it first:
#
#   make image    # Apple's container: builds and saves biko-server.tar
#
#   make web      # or Docker
#   docker buildx build --platform linux/amd64 -t biko-server .
#
# The builder runs natively and cross-compiles with zig, so building for
# another architecture needs no emulation.
#
# Run it with the data folder mounted at /data:
#
#   docker run -d --name biko -p 8080:8080 -v /srv/biko:/data biko-server
#   docker exec biko /biko-server invite
#
# It runs as UID 65532 by default; the mounted folder must be writable by it,
# or pass --user to match the folder's owner. Arguments after the image
# replace the default `serve` command line (add --trust-proxy behind a proxy).

FROM --platform=$BUILDPLATFORM rust:1.98-alpine AS build
ARG TARGETARCH
RUN apk add --no-cache musl-dev zig \
 && cargo install cargo-zigbuild --locked
RUN case "$TARGETARCH" in \
      amd64) echo x86_64-unknown-linux-musl ;; \
      arm64) echo aarch64-unknown-linux-musl ;; \
      *) echo "unsupported architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac > /rust-target \
 && rustup target add "$(cat /rust-target)"

COPY rust /src/rust
COPY web/dist /src/web/dist
WORKDIR /src/rust
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/rust/target \
    t="$(cat /rust-target)" \
 && cargo zigbuild -p biko-server --release --locked --target "$t" \
 && mkdir -p /out/tmp /out/data \
 && chmod 1777 /out/tmp \
 && cp "target/$t/release/biko-server" /out/biko-server

FROM scratch
COPY --from=build /out/biko-server /biko-server
# SQLite wants somewhere for temporary files.
COPY --from=build /out/tmp /tmp
COPY --from=build --chown=65532:65532 /out/data /data
USER 65532:65532
VOLUME /data
EXPOSE 8080
# The server shuts down gracefully on SIGINT. As PID 1 it ignores SIGTERM,
# which `docker stop` would otherwise send, then kill it after 10 seconds.
STOPSIGNAL SIGINT
ENTRYPOINT ["/biko-server"]
CMD ["serve", "--data", "/data", "--bind", "0.0.0.0:8080"]
