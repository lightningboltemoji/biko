# Entry points for the whole repository. Each part also builds on its own:
# rust/ is a Cargo workspace, web/ a Bun package, apple/ has its own Makefile.

.PHONY: all web server serve image app install icon test e2e check release

all: server

# The web app, into web/dist (prints its hash).
web:
	cd web && bun install && bun run build

# The server, with web/dist embedded: rust/target/release/biko-server.
server: web
	cd rust && cargo build -p biko-server --release

# For development: Vite at http://localhost:5173 with hot reload, proxying /v1
# (and the WebSocket) to a debug server on $(BIND) that answers only the API.
# Data in tmp/server (gitignored), and signup needs no invite. The wasm and the
# server are built once at start: after Rust changes, run `bun run wasm` in web/
# (Vite reloads) or restart. DATA=<dir> for another folder; ARGS for more server
# flags. Ctrl-C stops both.
DATA ?= tmp/server
BIND ?= 127.0.0.1:8080
ARGS ?=

serve:
	cd web && bun install && bun run wasm
	cd rust && cargo build -p biko-server --no-default-features
	rust/target/debug/biko-server serve --data $(DATA) --bind $(BIND) --open-signup $(ARGS) & pid=$$!; \
	trap 'kill $$pid 2>/dev/null' EXIT; \
	sleep 1; kill -0 $$pid 2>/dev/null || { echo "biko-server didn't start (is $(BIND) in use?)"; exit 1; }; \
	cd web && BIKO_SERVER=http://$(BIND) bun run dev

# The server as a scratch image for a Linux host, saved as biko.tar for
# `docker load` (Docker 24 or later). Built with Apple's container CLI from a
# copy of only what the image needs (a few MB; rust/target alone is tens of GB).
# ARCH=arm64 for an ARM host; DNS=<ip> if build steps can't resolve names.
ARCH ?= amd64
DNS ?=
IMAGE_CTX := rust/target/image-context

image: web
	rm -rf $(IMAGE_CTX) && mkdir -p $(IMAGE_CTX)/rust $(IMAGE_CTX)/web
	cp Dockerfile $(IMAGE_CTX)/
	cp -R rust/Cargo.toml rust/Cargo.lock rust/biko-core rust/biko-server rust/biko-wasm rust/biko-swift $(IMAGE_CTX)/rust/
	cp -R web/dist $(IMAGE_CTX)/web/
	container build --arch $(ARCH) --cpus 4 --memory 4g $(if $(DNS),--dns $(DNS)) -t biko:latest $(IMAGE_CTX)
	container image save --arch $(ARCH) -o $(IMAGE_CTX).tar biko:latest
	python3 scripts/oci-to-docker.py $(IMAGE_CTX).tar biko.tar biko:latest $(ARCH)

# apple/build/Biko.app (see apple/Makefile for release and signing options).
app:
	$(MAKE) -C apple app

# A release build of the Mac app into /Applications, quitting and reopening a
# running one.
install:
	$(MAKE) -C apple install

# The mark: apple/Resources/AppIcon.icon and web/public/favicon.svg, drawn by
# apple/scripts/make-icon.py.
icon:
	$(MAKE) -C apple icon

test:
	cd rust && cargo test --workspace
	cd web && bun run test
	$(MAKE) -C apple test

# Playwright in Chromium and WebKit, against the release server serving the web
# app, then against a split deployment (.agents/docs/deploy.md).
e2e: server
	cd web && bun run e2e && bun run e2e:split

check:
	cd rust && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo deny check
	cd web && bun run typecheck && bun run lint && bun run licenses

# `make release VERSION=0.1.1`: sets the version, commits, tags v0.1.1 and pushes
# main and the tag, which runs the Release workflow (scripts/release.sh).
release:
	scripts/release.sh "$(VERSION)"
