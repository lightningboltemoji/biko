#!/bin/sh
# RUSTC_WRAPPER for build-wasm.mjs (spec/reproducible-builds.md). Cargo mixes
# `rustc -vV` into every crate's -C metadata, and that output names the machine
# it runs on ("host: aarch64-apple-darwin"). The metadata seeds symbol hashes,
# which decide how the wasm is split and laid out, so a Mac and a Linux box
# would build different bytes from the same source. This reports CI's host to
# that one query and runs every compile unchanged.
#
# Cargo then takes that as the host: build scripts see it as HOST, and
# [target.x86_64-unknown-linux-gnu] settings in a Cargo config apply to them.
rustc="$1"
shift
if [ "$#" -eq 1 ] && [ "$1" = -vV ]; then
  out="$("$rustc" -vV)" || exit
  printf '%s\n' "$out" | sed 's/^host: .*$/host: x86_64-unknown-linux-gnu/'
else
  exec "$rustc" "$@"
fi
