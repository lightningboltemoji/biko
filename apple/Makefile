# Builds bikō.app: the Rust core as an xcframework, the Swift app with SwiftPM,
# then the bundle (with its share extension), signed.
#
#   make app                                    # debug: build/bikō.app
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
APP           := build/bikō.app
APPEX         := $(APP)/Contents/PlugIns/biko-share.appex

.PHONY: all core bindings xcframework app test sign notarize clean run icon install uninstall

all: app

# Paths into this checkout and Cargo's registry are remapped, so the library
# (and the app) carry no home folder and build the same anywhere.
CARGO_HOME    ?= $(HOME)/.cargo
CORE_RUSTFLAGS := --remap-path-prefix=$(CARGO_HOME)=/cargo --remap-path-prefix=$(ROOT)=/biko

# With `embedded`, the core carries biko-server and its bundled SQLite, which
# then serves GRDB too: its definitions win over the system's. It's built with
# snapshots, which GRDB declares on Apple platforms, so none of GRDB's calls
# still resolve to /usr/lib/libsqlite3.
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
	swift build -c $(SWIFT_CONFIG) $(SWIFT_FLAGS) --product biko
	swift build -c $(SWIFT_CONFIG) $(SWIFT_FLAGS) --product biko-share
	@rm -rf $(APP)
	@mkdir -p $(APP)/Contents/MacOS $(APP)/Contents/Resources
	@mkdir -p $(APPEX)/Contents/MacOS $(APPEX)/Contents/Resources
	@cp .build/$(SWIFT_CONFIG)/biko $(APP)/Contents/MacOS/biko
	@sed $(PLIST_SUBST) Resources/Info.plist > $(APP)/Contents/Info.plist
	@cp Resources/Acknowledgements.md ../LICENSE $(APP)/Contents/Resources/
	@mkdir -p $(APP)/Contents/Resources/Fonts
	@cp Resources/Fonts/*.ttf Resources/Fonts/OFL-*.txt $(APP)/Contents/Resources/Fonts/
	@# The icon, from AppIcon.icon: Assets.car carries its Liquid Glass layers
	@# (CFBundleIconName) and AppIcon.icns a flattened copy (CFBundleIconFile).
	@# Assets.car also carries the amber accent colour (NSAccentColorName). Paths are
	@# absolute: actool's shared ibtoold daemon resolves relative ones against its own
	@# working directory.
	@xcrun actool $(abspath Resources/Assets.xcassets) $(abspath Resources/AppIcon.icon) --compile $(abspath $(APP)/Contents/Resources) \
	  --platform macosx --target-device mac --minimum-deployment-target $(MACOS_MIN) --app-icon AppIcon --accent-color AccentColor \
	  --output-partial-info-plist $(abspath build/assets-partial.plist) >/dev/null
	@cp .build/$(SWIFT_CONFIG)/biko-share $(APPEX)/Contents/MacOS/biko-share
	@cp $(APP)/Contents/Resources/AppIcon.icns $(APP)/Contents/Resources/Assets.car $(APPEX)/Contents/Resources/
	@sed $(PLIST_SUBST) Resources/ShareInfo.plist > $(APPEX)/Contents/Info.plist
ifeq ($(SWIFT_CONFIG),release)
	@# Release builds drop debug symbols, whose object-file paths name this checkout.
	@strip -S -x $(APP)/Contents/MacOS/biko $(APPEX)/Contents/MacOS/biko-share
endif
	@$(MAKE) --no-print-directory sign
	@echo "built $(APP)"

# Inside out: the extension first, then the app, which seals Contents.
sign:
	codesign --force $(SIGN_FLAGS) --entitlements Resources/biko-share.entitlements --sign "$(CODESIGN_IDENTITY)" $(APPEX)
	codesign --force $(SIGN_FLAGS) --entitlements Resources/biko.entitlements --sign "$(CODESIGN_IDENTITY)" $(APP)

# Developer ID builds: zip, submit, staple. Make the profile once with
# `xcrun notarytool store-credentials`.
notarize:
	@test -n "$(NOTARY_PROFILE)" || (echo "set NOTARY_PROFILE" && exit 1)
	ditto -c -k --keepParent $(APP) build/biko.zip
	xcrun notarytool submit build/biko.zip --keychain-profile "$(NOTARY_PROFILE)" --wait
	xcrun stapler staple $(APP)

test: xcframework
	swift test

run: app
	open $(APP)

# Into /Applications, a release build unless CONFIG says otherwise. bikō keeps
# syncing with no window open, so a running copy is quit first (as ⌘Q would,
# so it sends its edits and stops the server inside it cleanly; the first time,
# macOS asks whether the terminal may control bikō), then the new one opens.
# The copy in build/ is unregistered, so its share extension doesn't shadow
# the installed one's.
INSTALLED     := /Applications/bikō.app
LSREGISTER    := /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
INSTALL_CONFIG = $(if $(filter command line,$(origin CONFIG)),$(CONFIG),release)
QUIT_BIKO      = if pgrep -qx biko; then \
	  osascript -e 'tell application id "$(BUNDLE_ID)" to quit' >/dev/null || exit 1; \
	  for i in $$(seq 75); do pgrep -qx biko || exit 0; sleep 0.2; done; \
	  echo "bikō didn't quit; quit it and run this again"; exit 1; \
	fi

install:
	$(MAKE) app CONFIG=$(INSTALL_CONFIG)
	@$(QUIT_BIKO)
	rm -rf $(INSTALLED)
	ditto $(APP) $(INSTALLED)
	@$(LSREGISTER) -u $(CURDIR)/$(APP) 2>/dev/null || true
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
