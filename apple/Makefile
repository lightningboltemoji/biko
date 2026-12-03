# Builds Biko.app: the Rust core as an xcframework, the Swift app with SwiftPM,
# then the bundle (with its share extension), signed.
#
#   make app                                    # debug: build/Biko.app
#   make app CONFIG=release                     # release
#   make install                                # release, into /Applications (CONFIG= for another)
#   make test                                   # Swift tests
#   make icon                                   # Resources/AppIcon.icon and the web favicon
#   make app CONFIG=release CODESIGN_IDENTITY=<Developer ID hash> && make notarize NOTARY_PROFILE=<profile>
#
# Signing: a self-signed certificate named "Biko" in the login keychain is used
# when present (found by its hash); otherwise the build is ad-hoc. Either way,
# reading the kept session from the login keychain prompts once per build: only
# a Team ID (Developer ID) stops that. Release builds take a Developer ID
# through CODESIGN_IDENTITY, which also enables notarization.

ROOT          := $(abspath ..)
RUST          := $(ROOT)/rust
CONFIG        ?= debug
ARCHS         ?= aarch64
ifeq ($(origin CODESIGN_IDENTITY),undefined)
  BIKO_CERT         := $(shell security find-identity -p codesigning 2>/dev/null | awk '/"Biko"/ { print $$2; exit }')
  CODESIGN_IDENTITY := $(or $(BIKO_CERT),-)
  TIMESTAMP         := --timestamp=none
else
  TIMESTAMP         := --timestamp
endif
ifeq ($(CODESIGN_IDENTITY),-)
  SIGN_FLAGS := --options runtime
else
  SIGN_FLAGS := --options runtime $(TIMESTAMP)
endif
BUNDLE_ID     ?= zip.tanner.biko
# The oldest macOS the app runs on, for the core, the asset catalog and both
# Info.plists. Package.swift's platforms says the same.
MACOS_MIN     := 26.0
# CFBundleShortVersionString: rust/Cargo.toml's, which `make release` sets.
VERSION       ?= $(shell sed -n '/^\[workspace\.package\]/,/^\[/ s/^version = "\(.*\)"$$/\1/p' $(RUST)/Cargo.toml)
# CFBundleVersion: bump it for each build you hand out (caches key on it).
BUILD         ?= 1
SWIFT_CONFIG  := $(if $(filter release,$(CONFIG)),release,debug)
FIRST_ARCH    := $(firstword $(ARCHS))

.PHONY: all core bindings xcframework app test sign notarize clean run icon install uninstall

all: app

# Paths into this checkout and Cargo's registry are remapped, so the library
# (and the app) carry no home folder and build the same anywhere.
CARGO_HOME    ?= $(HOME)/.cargo
CORE_RUSTFLAGS := --remap-path-prefix=$(CARGO_HOME)=/cargo --remap-path-prefix=$(ROOT)=/biko

# With `embedded`, the core carries biko-server (without the web app), so the
# app can keep notes on this Mac with no server to run (decisions/embedded.md).
# Its bundled SQLite then serves GRDB too, whose definitions win over the
# system's: built with snapshots, which GRDB declares on Apple platforms, so
# none of GRDB's calls still resolve to /usr/lib/libsqlite3.
core:
	@for a in $(ARCHS); do \
	  MACOSX_DEPLOYMENT_TARGET=$(MACOS_MIN) RUSTFLAGS="$(CORE_RUSTFLAGS)" LIBSQLITE3_FLAGS=SQLITE_ENABLE_SNAPSHOT cargo build --manifest-path $(RUST)/Cargo.toml -p biko-swift --features embedded --release --target $$a-apple-darwin || exit 1; \
	done

bindings: core
	@mkdir -p build/generated
	@# Run from the workspace: library mode reads `cargo metadata` in the current folder.
	@cd $(RUST) && cargo run -q -p biko-swift --bin uniffi-bindgen -- \
	  generate --library target/$(FIRST_ARCH)-apple-darwin/release/libbiko_swift.dylib \
	  --language swift --out-dir $(CURDIR)/build/generated
	@mkdir -p Sources/BikoCore
	@cp build/generated/biko_swift.swift Sources/BikoCore/biko_swift.swift

xcframework: bindings
	@mkdir -p build/headers build/lib
	@cp build/generated/biko_swiftFFI.h build/headers/
	@cp build/generated/biko_swiftFFI.modulemap build/headers/module.modulemap
	@lipo -create $(foreach a,$(ARCHS),$(RUST)/target/$(a)-apple-darwin/release/libbiko_swift.a) -output build/lib/libbiko_swift.a
	@rm -rf BikoCore.xcframework
	@xcodebuild -create-xcframework -library build/lib/libbiko_swift.a -headers build/headers -output BikoCore.xcframework >/dev/null
	@echo "built BikoCore.xcframework for $(ARCHS)"

PLIST_SUBST   := -e 's/__BUNDLE_ID__/$(BUNDLE_ID)/g' -e 's/__VERSION__/$(VERSION)/g' -e 's/__BUILD__/$(BUILD)/g' -e 's/__MACOS_MIN__/$(MACOS_MIN)/g'

# Swift embeds #file and debug paths too; remap them the same way.
SWIFT_FLAGS   := -Xswiftc -file-prefix-map -Xswiftc $(ROOT)=/biko -Xswiftc -debug-prefix-map -Xswiftc $(ROOT)=/biko

app: xcframework
	swift build -c $(SWIFT_CONFIG) $(SWIFT_FLAGS) --product Biko
	swift build -c $(SWIFT_CONFIG) $(SWIFT_FLAGS) --product BikoShare
	@rm -rf build/Biko.app
	@mkdir -p build/Biko.app/Contents/MacOS build/Biko.app/Contents/Resources
	@mkdir -p build/Biko.app/Contents/PlugIns/BikoShare.appex/Contents/MacOS build/Biko.app/Contents/PlugIns/BikoShare.appex/Contents/Resources
	@cp .build/$(SWIFT_CONFIG)/Biko build/Biko.app/Contents/MacOS/Biko
	@sed $(PLIST_SUBST) Resources/Info.plist > build/Biko.app/Contents/Info.plist
	@cp Resources/Acknowledgements.md ../LICENSE build/Biko.app/Contents/Resources/
	@# Console's fonts (PLAN §13.1, §14), registered for the process at launch.
	@mkdir -p build/Biko.app/Contents/Resources/Fonts
	@cp Resources/Fonts/*.ttf Resources/Fonts/OFL-*.txt build/Biko.app/Contents/Resources/Fonts/
	@# The icon, from AppIcon.icon: Assets.car carries its Liquid Glass layers
	@# (CFBundleIconName) and AppIcon.icns a flattened copy (CFBundleIconFile).
	@# Assets.car also carries the amber accent colour (NSAccentColorName). Paths are
	@# absolute: actool's shared ibtoold daemon resolves relative ones against its own
	@# working directory.
	@xcrun actool $(abspath Resources/Assets.xcassets) $(abspath Resources/AppIcon.icon) --compile $(abspath build/Biko.app/Contents/Resources) \
	  --platform macosx --target-device mac --minimum-deployment-target $(MACOS_MIN) --app-icon AppIcon --accent-color AccentColor \
	  --output-partial-info-plist $(abspath build/assets-partial.plist) >/dev/null
	@cp .build/$(SWIFT_CONFIG)/BikoShare build/Biko.app/Contents/PlugIns/BikoShare.appex/Contents/MacOS/BikoShare
	@cp build/Biko.app/Contents/Resources/AppIcon.icns build/Biko.app/Contents/Resources/Assets.car build/Biko.app/Contents/PlugIns/BikoShare.appex/Contents/Resources/
	@sed $(PLIST_SUBST) Resources/ShareInfo.plist > build/Biko.app/Contents/PlugIns/BikoShare.appex/Contents/Info.plist
ifeq ($(SWIFT_CONFIG),release)
	@# Release builds drop debug symbols, whose object-file paths name this checkout.
	@strip -S -x build/Biko.app/Contents/MacOS/Biko build/Biko.app/Contents/PlugIns/BikoShare.appex/Contents/MacOS/BikoShare
endif
	@$(MAKE) --no-print-directory sign
	@echo "built build/Biko.app"

# Inside out: the extension first, then the app, which seals Contents.
sign:
	codesign --force $(SIGN_FLAGS) --entitlements Resources/BikoShare.entitlements --sign "$(CODESIGN_IDENTITY)" build/Biko.app/Contents/PlugIns/BikoShare.appex
	codesign --force $(SIGN_FLAGS) --entitlements Resources/Biko.entitlements --sign "$(CODESIGN_IDENTITY)" build/Biko.app

# Developer ID builds: zip, submit, staple. Make the profile once with
# `xcrun notarytool store-credentials`.
notarize:
	@test -n "$(NOTARY_PROFILE)" || (echo "set NOTARY_PROFILE" && exit 1)
	ditto -c -k --keepParent build/Biko.app build/Biko.zip
	xcrun notarytool submit build/Biko.zip --keychain-profile "$(NOTARY_PROFILE)" --wait
	xcrun stapler staple build/Biko.app

test: xcframework
	swift test

run: app
	open build/Biko.app

# Into /Applications, a release build unless CONFIG says otherwise. bikō keeps
# syncing with no window open, so a running copy is quit first (as ⌘Q would,
# so it sends its edits and stops the server inside it cleanly; the first time,
# macOS asks whether the terminal may control bikō), then the new one opens.
# The copy in build/ is unregistered, so its share extension doesn't shadow
# the installed one's.
INSTALLED     := /Applications/Biko.app
LSREGISTER    := /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
INSTALL_CONFIG = $(if $(filter command line,$(origin CONFIG)),$(CONFIG),release)
QUIT_BIKO      = if pgrep -qx Biko; then \
	  osascript -e 'tell application id "$(BUNDLE_ID)" to quit' >/dev/null || exit 1; \
	  for i in $$(seq 75); do pgrep -qx Biko || exit 0; sleep 0.2; done; \
	  echo "bikō didn't quit; quit it and run this again"; exit 1; \
	fi

install:
	$(MAKE) app CONFIG=$(INSTALL_CONFIG)
	@$(QUIT_BIKO)
	rm -rf $(INSTALLED)
	ditto build/Biko.app $(INSTALLED)
	@$(LSREGISTER) -u $(CURDIR)/build/Biko.app 2>/dev/null || true
	open $(INSTALLED)
	@echo "installed $(INSTALLED)"

uninstall:
	@$(QUIT_BIKO)
	rm -rf $(INSTALLED)

# The mark, drawn by scripts/make-icon.py: Resources/AppIcon.icon and
# ../web/public/favicon.svg. RENDERS=<dir> also renders every appearance.
icon:
	python3 scripts/make-icon.py $(if $(RENDERS),--renders $(RENDERS))

clean:
	rm -rf build .build BikoCore.xcframework
	rm -f Sources/BikoCore/biko_swift.swift
