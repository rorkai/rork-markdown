SWIFT := xcrun swift
SWIFT_FORMAT := xcrun swift-format
CHECK_SWIFT_PACKAGE ?= ios/Tools/CheckSwift
CHECK_SWIFT_BUILD ?= $(CHECK_SWIFT_PACKAGE)/.build
BUILD_CHECK_SWIFT = env $(addprefix -u ,$(shell git rev-parse --local-env-vars)) $(SWIFT) build --package-path "$(CHECK_SWIFT_PACKAGE)" --scratch-path "$(CHECK_SWIFT_BUILD)"
CHECK_SWIFT = $(BUILD_CHECK_SWIFT) --quiet --product check-swift && "$$($(BUILD_CHECK_SWIFT) --show-bin-path)/check-swift"
SWIFT_SOURCES := Package.swift ios
SCHEME := rork-markdown-Package
DERIVED_DATA := .build/xcode
DOCS_ARCHIVES := $(addprefix $(DERIVED_DATA)/Build/Products/Debug-iphonesimulator/,RorkMarkdown.doccarchive RorkMarkdownScrollView.doccarchive)
DOCS_ARCHIVE := .build/rork-markdown.doccarchive
DOCS_SITE := .build/docs-site
WARNINGS_AS_ERRORS := SWIFT_TREAT_WARNINGS_AS_ERRORS=YES
NEWEST_IPHONE = $(shell xcrun simctl list devices available iPhone | grep -Eo '[0-9A-F]{8}-([0-9A-F]{4}-){3}[0-9A-F]{12}' | tail -1)
DESTINATION ?= platform=iOS Simulator,id=$(NEWEST_IPHONE)
ifeq ($(CI_TESTS),1)
TEST_BUILD_SETTINGS := SWIFT_OPTIMIZATION_LEVEL=-O SWIFT_COMPILATION_MODE=wholemodule 'OTHER_SWIFT_FLAGS=$$(inherited) -assert-config Debug'
TEST_OPTIONS := -parallel-testing-enabled NO
endif
TEST_RESULTS ?=
ROOT ?= .
REVISIONS ?= origin/main..HEAD
CARGO := cargo
XTASK_MANIFEST ?= Cargo.toml
XTASK = $(CARGO) run --quiet --locked --manifest-path "$(XTASK_MANIFEST)" --package xtask --
CBINDGEN ?= mise exec -- cbindgen
GRADLE := mise exec -- android/gradlew --project-dir android
EMULATOR_ABI := $(if $(filter arm64,$(shell uname -m)),arm64-v8a,x86_64)
ANDROID_RUST_TARGETS := aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
ANDROID_AAR := android/rork-markdown/build/outputs/aar/rork-markdown-release.aar
ANDROID_DOCS := android/build/dokka/html
MAVEN_REPOSITORY := .build/release/maven
ANDROID_ARCHIVE := .build/release/rork-markdown-android.zip
TYPOS := mise exec -- typos
FFI_CRATE := rork-markdown-ffi
HEADER := crates/$(FFI_CRATE)/include/rork_markdown.h
CBINDGEN_ARGUMENTS = --config crates/$(FFI_CRATE)/cbindgen.toml --crate $(FFI_CRATE)
PANIC_BUILD := .build/panics
PANIC_CHECKS := ios/Checks/PanicChecks
STREAM_CHECKS := ios/Checks/StreamChecks
STREAM_BUILD := .build/stream
SIMULATOR_RUST_TARGET := aarch64-apple-ios-sim
SIMULATOR_SWIFTC = xcrun --sdk iphonesimulator swiftc -target arm64-apple-ios26.0-simulator -O -swift-version 6 -package-name rork_markdown -enable-upcoming-feature ExistentialAny -enable-upcoming-feature InternalImportsByDefault -enable-upcoming-feature MemberImportVisibility
DOCUMENTS = $(sort $(wildcard fixtures/documents/*.md))
STREAM_DOCUMENTS = $(DOCUMENTS) $(sort $(wildcard fixtures/short-documents/*.md))
XCFRAMEWORK := .build/xcframework/CRorkMarkdown.xcframework
SIMULATOR_SLICE := $(XCFRAMEWORK)/ios-arm64_x86_64-simulator
NEIGHBOR_CRATE := rork-markdown-neighbor
LINK_CHECK_BUILD := .build/link-check
LINK_CHECK_PROJECT := ios/Checks/LinkCheck/LinkCheck.xcodeproj
LINK_CHECK_PRODUCTS := $(LINK_CHECK_BUILD)/xcode/Build/Products
LINK_CHECK_APP := $(LINK_CHECK_PRODUCTS)/Release-iphonesimulator/RorkMarkdownLinkCheck.app
LINK_CHECK_BINARIES = $(LINK_CHECK_PRODUCTS)/Release-iphoneos/RorkMarkdownLinkCheck.app/RorkMarkdownLinkCheck $(LINK_CHECK_APP)/RorkMarkdownLinkCheck $(LINK_CHECK_PRODUCTS)/Release-maccatalyst/RorkMarkdownLinkCheck.app/Contents/MacOS/RorkMarkdownLinkCheck
NEIGHBOR_LIBRARY := release/librork_markdown_neighbor.a
LINK_CHECK_BUNDLE := com.example.RorkMarkdownLinkCheck
LINK_CHECK_OUTCOME := tmp/link-check.txt
LINK_CHECK_LOG := process == "RorkMarkdownLinkCheck" OR (eventMessage CONTAINS "RorkMarkdownLinkCheck" AND (category IN {"process", "Process", "ProcessWorkspace", "Watchdog"} OR process == "launchd_sim" OR eventMessage CONTAINS "termination"))
RELEASE_VERSION ?= 0.1.0
RELEASE_ARCHIVE := .build/release/CRorkMarkdown.xcframework.zip
SPEC := .build/spec/commonmark-0.31.2.txt
SPEC_URL := https://raw.githubusercontent.com/commonmark/commonmark-spec/0.31.2/spec.txt
SPEC_SHA256 := 257c41ad946f7a1414a499aca402a1aa8fdac3678532266611348c1cf54f4b80
GFM_SPEC := .build/spec/gfm-0.29.0.gfm.13.txt
GFM_SPEC_URL := https://raw.githubusercontent.com/github/cmark-gfm/0.29.0.gfm.13/test/spec.txt
GFM_SPEC_SHA256 := 7d8e5814befec287ac116786d81ff14e0adc9b13295b4494649e995408fd871c
UNICODE_VERSION := 18.0.0
UNICODE_URL := https://www.unicode.org/Public/$(UNICODE_VERSION)/ucd
CATEGORIES := .build/tables/unicode-$(UNICODE_VERSION)/DerivedGeneralCategory.txt
CATEGORIES_SHA256 := d6b151d2d40ee9b1876d26f417980f45ffae47b6055ccf7203cb31f07a030f94
CASE_FOLDING := .build/tables/unicode-$(UNICODE_VERSION)/CaseFolding.txt
CASE_FOLDING_SHA256 := a004797658a457bec4dc11683e39f69249ea3b595b752dbea6721c4c9f587b0d
GRAPHEME_BREAKS := .build/tables/unicode-$(UNICODE_VERSION)/GraphemeBreakProperty.txt
GRAPHEME_BREAKS_SHA256 := 0839dcb79e4ac639ecd538b1abf7c9d22e3f9dd265b7e182d33627aa4d75b45a
EAST_ASIAN_WIDTHS := .build/tables/unicode-$(UNICODE_VERSION)/EastAsianWidth.txt
EAST_ASIAN_WIDTHS_SHA256 := a0cf29eacd00cfcaec4381c6b7c281685f18dbb4e7ff82b4076ccb342ca839aa
ENTITIES_COMMIT := 0e5eabb91d82edb925bfc55f7106082d8bf807ba
ENTITIES := .build/tables/html-build-$(ENTITIES_COMMIT)/entities.json
ENTITIES_SHA256 := d741d877ac77c4194c4ad526b5b4a19aef8dfe411ab840a466891cdbb9f362e6
TABLE_DATA := $(CATEGORIES) $(CASE_FOLDING) $(ENTITIES) $(GRAPHEME_BREAKS) $(EAST_ASIAN_WIDTHS)
TABLES := crates/rork-markdown-core/src/characters/tables.rs
MATH_BUILD := .build/math
MATH_CLASSES := $(MATH_BUILD)/MathClass-15.txt
MATH_CLASSES_SHA256 := b28179bb8c2e9a4e483e7a96a2ab26ae5ecc6741ee611ea3fd5d0df2363bede9
UNICODE_XML_COMMIT := 0f766d761eebd0908b4f2cfaa30cf9b06bdc79b0
UNICODE_XML := $(MATH_BUILD)/xml-entities-$(UNICODE_XML_COMMIT)/unicode.xml
UNICODE_XML_SHA256 := 8ad442b9360ea43f3ba0704f033c4e6db4c15356184838d000a4ac12182fb935
KATEX_VERSION := 0.19.1
KATEX_SYMBOLS := $(MATH_BUILD)/katex-$(KATEX_VERSION)/symbols.ts
KATEX_SYMBOLS_SHA256 := 88bf41a79569d9c860292049e897cbd12019dd43f7e3e0044e39ca5deb356b84
MATH_SYMBOLS := crates/rork-markdown-math/symbols.txt
MATH_TABLES := crates/rork-markdown-math/src/symbols/tables.rs
MATH_DIFFERENCES := crates/rork-markdown-math/symbol-differences.txt
MATH_SOURCES := $(UNICODE_XML) $(MATH_CLASSES) $(KATEX_SYMBOLS)
STIX_TAG := v2.13b171
MATH_FONT := $(MATH_BUILD)/stixfonts-$(STIX_TAG)/STIXTwoMath-Regular.otf
MATH_FONT_SHA256 := 3a5f3f26f40d5698b3c62dd085d48d6663696a3f80825aab8b553d5097518e8c
TEXT_FONT_DIRECTORY := $(MATH_BUILD)/stixfonts-$(STIX_TAG)
TEXT_FONT := $(TEXT_FONT_DIRECTORY)/STIXTwoText-Regular.otf
BOLD_TEXT_FONT := $(TEXT_FONT_DIRECTORY)/STIXTwoText-Bold.otf
ITALIC_TEXT_FONT := $(TEXT_FONT_DIRECTORY)/STIXTwoText-Italic.otf
BOLD_ITALIC_TEXT_FONT := $(TEXT_FONT_DIRECTORY)/STIXTwoText-BoldItalic.otf
STIXTwoText-Regular_SHA256 := c4864ca6ec071c2d31d0d8309001faa1ee3517fffb53a31a405a697b71f52ca1
STIXTwoText-Bold_SHA256 := 7ef76c666a6704f76ed3fa27bcdda55b36e558b5c2c93b49b03d854db96bdeb5
STIXTwoText-Italic_SHA256 := cd64481fd10b69469074a3a8172fb5a22cb4116941d8aceafb8c77756b563df8
STIXTwoText-BoldItalic_SHA256 := 90e88f2ac79d6c00a5ce2d8446bfdf9457aed6afc1159cde33262979d82c8586
TEXT_FONTS := $(TEXT_FONT) $(BOLD_TEXT_FONT) $(ITALIC_TEXT_FONT) $(BOLD_ITALIC_TEXT_FONT)
NOTO_COMMIT := 1aaeb679c5818b9de345434746aee04a84dd056b
FALLBACK_FONT := $(MATH_BUILD)/noto-$(NOTO_COMMIT)/NotoSansArmenian-Regular.otf
FALLBACK_FONT_SHA256 := d382369b75f3dfeb375bceb403a72534d5cebc7e6b2bad45693097f0812a6e59
MATH_FONTS := $(MATH_FONT) $(TEXT_FONTS) $(FALLBACK_FONT)
MATH_FONT_OPTIONS = --font $(MATH_FONT) --text-font $(TEXT_FONT) --bold-text-font $(BOLD_TEXT_FONT) --italic-text-font $(ITALIC_TEXT_FONT) --bold-italic-text-font $(BOLD_ITALIC_TEXT_FONT) --fallback-font $(FALLBACK_FONT)
MATH_FORMULAS := crates/rork-markdown-layout/tests/math/formulas.txt
MATH_REFERENCES := crates/rork-markdown-layout/tests/math
PLAYWRIGHT_VERSION := 1.66.0
PLAYWRIGHT_BROWSERS := $(MATH_BUILD)/playwright
WEBKIT := $(PLAYWRIGHT_BROWSERS)/webkit-2405/pw_run.sh
ifeq ($(shell uname),Darwin)
FIREFOX := $(PLAYWRIGHT_BROWSERS)/firefox-1586/firefox/Nightly.app/Contents/MacOS/firefox
else
FIREFOX := $(PLAYWRIGHT_BROWSERS)/firefox-1586/firefox/firefox
endif
CHROMIUM := $(PLAYWRIGHT_BROWSERS)/chromium_headless_shell-1259/chrome-headless-shell-*/chrome-headless-shell
BROWSER_DATA := $(CURDIR)/$(MATH_BUILD)/browser-data
NOTICES_BUILD := .build/notices
FUZZ_ARGUMENTS ?= --cases 1000
FUZZ_OUTPUT := .build/fuzz
MIRI_TOOLCHAIN := nightly-2026-12-11
BENCHMARK_PROJECT := ios/Benchmark/Benchmark.xcodeproj
BENCHMARK_DATA := .build/benchmark
BENCHMARK_APP := $(BENCHMARK_DATA)/Build/Products/Release-iphonesimulator/RorkMarkdownBenchmark.app
DEMO_PROJECT := ios/Demo/Demo.xcodeproj
DEMO_DATA := .build/demo
DEMO_APP := $(DEMO_DATA)/Build/Products/Release-iphonesimulator/RorkMarkdownDemo.app
DEMO_SCENARIO ?= chat
SIMULATOR ?= $(NEWEST_IPHONE)
BENCHMARK_ARGUMENTS ?=
BENCHMARK_CORE_ARGUMENTS ?=
GEOMETRY ?= .build/document-geometry

.PHONY: setup format lint check-message check-commits test-check-swift build test docs docs-android docs-site-ios docs-site header fixtures documents check-rust test-layout-release check-spec check-header-import check-panics test-build check-abi-build check-abi check-link-build check-link install-ndk maven-repository android-release-archive check-android-release check-android-signing check-android test-android test-newest-compose check xcframework benchmark-build benchmark benchmark-android benchmark-core document-geometry demo-build demo demo-android fuzz fuzz-math fuzz-excerpts miri tables check-tables math-tables check-math-tables math-symbols check-math-symbols math-font android-assets math-references notices check-notices release-archive check-release

setup:
	mise install
	$(SWIFT) build --package-path "$(CHECK_SWIFT_PACKAGE)"
	$(CARGO) build --locked --package xtask
	git config core.hooksPath .githooks

format:
	$(SWIFT_FORMAT) format --in-place --recursive --parallel $(SWIFT_SOURCES)

lint:
	cd "$(ROOT)" && $(SWIFT_FORMAT) lint --strict --recursive --parallel $(SWIFT_SOURCES)
	@documentation=$$(mktemp) && trap 'rm -f "$$documentation"' EXIT; \
	$(CHECK_SWIFT) --root "$(ROOT)" --documentation "$$documentation"; swift=$$?; \
	$(XTASK) doc-comments "$$documentation" && exit $$swift
	$(XTASK) rust-source --root "$(ROOT)"
	$(XTASK) markdown --root "$(ROOT)"
	$(TYPOS) --config "$(ROOT)/.typos.toml" "$(ROOT)"

check-message:
	$(XTASK) commit-message "$(MESSAGE)"

check-commits:
	$(XTASK) commits $(REVISIONS)

test-check-swift:
	$(SWIFT) test --package-path "$(CHECK_SWIFT_PACKAGE)"

build: xcframework
	xcodebuild build -quiet -scheme $(SCHEME) -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DERIVED_DATA) $(WARNINGS_AS_ERRORS)

test-build: xcframework
	xcodebuild build-for-testing -quiet -scheme $(SCHEME) -destination '$(DESTINATION)' -derivedDataPath $(DERIVED_DATA) $(WARNINGS_AS_ERRORS) $(TEST_BUILD_SETTINGS)

test: test-build
	xcodebuild test-without-building $(TEST_OPTIONS) -quiet -scheme $(SCHEME) -destination '$(DESTINATION)' -derivedDataPath $(DERIVED_DATA) $(if $(TEST_RESULTS),-resultBundlePath '$(TEST_RESULTS)')

benchmark-build: xcframework
	xcodebuild build -quiet -project $(BENCHMARK_PROJECT) -scheme RorkMarkdownBenchmark -configuration Release -destination 'generic/platform=iOS Simulator' -derivedDataPath $(BENCHMARK_DATA)

benchmark: benchmark-build
	xcrun simctl bootstatus $(SIMULATOR) -b
	xcrun simctl install $(SIMULATOR) $(BENCHMARK_APP)
	xcrun simctl launch --console-pty --terminate-running-process $(SIMULATOR) com.example.RorkMarkdownBenchmark $(BENCHMARK_ARGUMENTS) | grep '^BENCHMARK'

document-geometry: benchmark-build
	mkdir -p "$(GEOMETRY)"
	xcrun simctl bootstatus $(SIMULATOR) -b
	xcrun simctl install $(SIMULATOR) $(BENCHMARK_APP)
	xcrun simctl launch --console-pty --terminate-running-process $(SIMULATOR) com.example.RorkMarkdownBenchmark -scenario document-geometry -output "$$(cd "$(GEOMETRY)" && pwd)" $(BENCHMARK_ARGUMENTS) | grep '^Wrote'

demo-build: xcframework
	xcodebuild build -quiet -project $(DEMO_PROJECT) -scheme RorkMarkdownDemo -configuration Release -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DEMO_DATA)

demo: demo-build
	xcrun simctl bootstatus $(SIMULATOR) -b
	xcrun simctl install $(SIMULATOR) $(DEMO_APP)
	xcrun simctl launch --terminate-running-process $(SIMULATOR) com.example.RorkMarkdownDemo -scenario $(DEMO_SCENARIO)

benchmark-core:
	$(CARGO) run --quiet --locked --release --package rork-markdown-benchmark --bin benchmark -- $(BENCHMARK_CORE_ARGUMENTS)

docs: xcframework
	xcodebuild docbuild -quiet -scheme $(SCHEME) -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DERIVED_DATA) $(WARNINGS_AS_ERRORS) OTHER_DOCC_FLAGS=--warnings-as-errors

docs-android:
	$(GRADLE) :dokkaGenerateHtml

docs-site-ios: docs
	rm -rf $(DOCS_ARCHIVE) $(DOCS_SITE)
	xcrun docc merge $(DOCS_ARCHIVES) --output-path $(DOCS_ARCHIVE) --synthesized-landing-page-name rork-markdown
	xcrun docc process-archive transform-for-static-hosting $(DOCS_ARCHIVE) --output-path $(DOCS_SITE) --hosting-base-path rork-markdown

docs-site: docs-site-ios docs-android
	cp -R $(ANDROID_DOCS) $(DOCS_SITE)/android
	cp docs/site/index.html $(DOCS_SITE)/index.html

xcframework:
	ios/Sources/CRorkMarkdown/build-xcframework.sh

release-archive: xcframework
	mkdir -p $(dir $(RELEASE_ARCHIVE))
	rm -f $(RELEASE_ARCHIVE)
	ditto -c -k --norsrc --noextattr --noacl --keepParent $(XCFRAMEWORK) $(RELEASE_ARCHIVE)

check-release: release-archive
	scripts/check-release.sh "$(RELEASE_VERSION)" $(RELEASE_ARCHIVE) $(SIMULATOR)

header:
	$(CBINDGEN) $(CBINDGEN_ARGUMENTS) --output $(HEADER)

fixtures:
	$(CARGO) run --quiet --locked --package rork-markdown-oracle --bin fixtures
	RORK_MARKDOWN_WRITE_FIXTURES=1 $(CARGO) test --quiet --locked --package rork-markdown-layout --test display_list_fixtures --test accessibility

documents:
	$(CARGO) run --quiet --locked --package rork-markdown-benchmark --bin documents

check-rust: check-spec check-tables check-math-tables check-math-symbols check-notices $(MATH_FONTS)
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	$(CARGO) build -p rork-markdown-math --target wasm32-unknown-unknown --locked
	$(CARGO) clippy -p $(FFI_CRATE) --all-targets --locked --features panic-injection -- -D warnings
	$(CARGO) test --workspace --locked
	$(CARGO) test -p $(FFI_CRATE) --locked --features panic-injection
	@expected=$$(mktemp) && trap 'rm -f "$$expected"' EXIT && $(CBINDGEN) $(CBINDGEN_ARGUMENTS) --output "$$expected" && cmp -s "$$expected" $(HEADER) || { echo "$(HEADER) does not match the FFI crate. Run make header and commit the result." >&2; exit 1; }

test-layout-release: $(MATH_FONTS)
	$(CARGO) test -p rork-markdown-layout --release --locked

check-spec: $(SPEC) $(GFM_SPEC)
	$(XTASK) spec "$(SPEC)" "$(GFM_SPEC)"

define download
mkdir -p $(@D)
curl --fail --silent --show-error --location --retry 5 --retry-all-errors --output "$@.download" "$(1)"
@echo "$(2)  $@.download" | shasum -a 256 --check --status || { rm -f "$@.download"; echo "$(1) did not match the SHA-256 that the Makefile pins." >&2; exit 1; }
mv "$@.download" "$@"
endef

$(SPEC):
	$(call download,$(SPEC_URL),$(SPEC_SHA256))

$(GFM_SPEC):
	$(call download,$(GFM_SPEC_URL),$(GFM_SPEC_SHA256))

$(CATEGORIES):
	$(call download,$(UNICODE_URL)/extracted/DerivedGeneralCategory.txt,$(CATEGORIES_SHA256))

$(CASE_FOLDING):
	$(call download,$(UNICODE_URL)/CaseFolding.txt,$(CASE_FOLDING_SHA256))

$(GRAPHEME_BREAKS):
	$(call download,$(UNICODE_URL)/auxiliary/GraphemeBreakProperty.txt,$(GRAPHEME_BREAKS_SHA256))

$(EAST_ASIAN_WIDTHS):
	$(call download,$(UNICODE_URL)/EastAsianWidth.txt,$(EAST_ASIAN_WIDTHS_SHA256))

$(ENTITIES):
	$(call download,https://raw.githubusercontent.com/whatwg/html-build/$(ENTITIES_COMMIT)/entities/out/entities.json,$(ENTITIES_SHA256))

tables: $(TABLE_DATA)
	$(XTASK) tables $(TABLE_DATA) --output $(TABLES)

check-tables: $(TABLE_DATA)
	@generated=$$(mktemp) && trap 'rm -f "$$generated"' EXIT && $(XTASK) tables $(TABLE_DATA) --output "$$generated" && cmp -s "$$generated" $(TABLES) || { echo "$(TABLES) does not match its generator. Run make tables and commit the result." >&2; exit 1; }

$(MATH_CLASSES):
	$(call download,https://www.unicode.org/Public/math/revision-15/MathClass-15.txt,$(MATH_CLASSES_SHA256))

$(UNICODE_XML):
	$(call download,https://raw.githubusercontent.com/w3c/xml-entities/$(UNICODE_XML_COMMIT)/unicode.xml,$(UNICODE_XML_SHA256))

$(KATEX_SYMBOLS):
	$(call download,https://raw.githubusercontent.com/KaTeX/KaTeX/v$(KATEX_VERSION)/src/symbols.ts,$(KATEX_SYMBOLS_SHA256))

math-tables: $(MATH_CLASSES)
	$(XTASK) math-tables $(MATH_SYMBOLS) $(MATH_CLASSES) --output $(MATH_TABLES)

check-math-tables: $(MATH_CLASSES)
	@$(XTASK) math-tables $(MATH_SYMBOLS) $(MATH_CLASSES) --output $(MATH_BUILD)/tables.rs && { cmp -s $(MATH_BUILD)/tables.rs $(MATH_TABLES) || { echo "$(MATH_TABLES) does not match its generator. Run make math-tables and commit the result." >&2; exit 1; }; }

math-symbols: $(MATH_SOURCES)
	$(XTASK) math-symbols $(MATH_SYMBOLS) $(MATH_SOURCES) --output $(MATH_DIFFERENCES)

check-math-symbols: $(MATH_SOURCES)
	@$(XTASK) math-symbols $(MATH_SYMBOLS) $(MATH_SOURCES) --output $(MATH_BUILD)/symbol-differences.txt && { cmp -s $(MATH_BUILD)/symbol-differences.txt $(MATH_DIFFERENCES) || { echo "$(MATH_DIFFERENCES) does not match $(MATH_SYMBOLS) and the files it is compared with. Run make math-symbols, review each changed line and commit the result." >&2; exit 1; }; }

$(MATH_FONT):
	$(call download,https://raw.githubusercontent.com/stipub/stixfonts/$(STIX_TAG)/fonts/static_otf/STIXTwoMath-Regular.otf,$(MATH_FONT_SHA256))

$(TEXT_FONTS): $(TEXT_FONT_DIRECTORY)/%.otf:
	$(call download,https://raw.githubusercontent.com/stipub/stixfonts/$(STIX_TAG)/fonts/static_otf/$*.otf,$($*_SHA256))

$(FALLBACK_FONT):
	$(call download,https://raw.githubusercontent.com/notofonts/notofonts.github.io/$(NOTO_COMMIT)/fonts/NotoSansArmenian/unhinted/otf/NotoSansArmenian-Regular.otf,$(FALLBACK_FONT_SHA256))

math-font: $(MATH_FONTS)

android-assets: $(MATH_FONT)
	mkdir -p "$(OUTPUT)" && cp $(MATH_FONT) LICENSE NOTICE "$(OUTPUT)"

math-references: $(MATH_FONTS)
	PLAYWRIGHT_BROWSERS_PATH="$(PLAYWRIGHT_BROWSERS)" npx --yes playwright@$(PLAYWRIGHT_VERSION) install --only-shell webkit firefox chromium
	mkdir -p "$(BROWSER_DATA)/firefox/profile" "$(BROWSER_DATA)/firefox/data" "$(BROWSER_DATA)/firefox/local" "$(BROWSER_DATA)/chromium"
	$(XTASK) math-references $(MATH_FORMULAS) $(MATH_FONT_OPTIONS) --output $(MATH_REFERENCES)/webkit.txt $(WEBKIT) --headless
	$(XTASK) math-references $(MATH_FORMULAS) $(MATH_FONT_OPTIONS) --output $(MATH_REFERENCES)/gecko.txt env "MOZ_APP_DATA=$(BROWSER_DATA)/firefox/data" "MOZ_LOCAL_APP_DATA=$(BROWSER_DATA)/firefox/local" $(FIREFOX) --headless -no-remote -profile "$(BROWSER_DATA)/firefox/profile"
	$(XTASK) math-references $(MATH_FORMULAS) $(MATH_FONT_OPTIONS) --output $(MATH_REFERENCES)/chromium.txt $(CHROMIUM) "--user-data-dir=$(BROWSER_DATA)/chromium" --no-first-run

notices:
	$(XTASK) notices NOTICE --output NOTICE

check-notices:
	@mkdir -p $(NOTICES_BUILD) && $(XTASK) notices NOTICE --output $(NOTICES_BUILD)/NOTICE && { cmp -s $(NOTICES_BUILD)/NOTICE NOTICE || { echo "NOTICE does not match the crates that the C library compiles in. Run make notices and commit the result." >&2; exit 1; }; }

fuzz-math: $(MATH_FONTS)
	$(CARGO) run --quiet --locked --profile fuzz --package xtask -- fuzz-math $(MATH_FONT_OPTIONS) --output $(FUZZ_OUTPUT) $(FUZZ_ARGUMENTS)

fuzz-excerpts:
	$(CARGO) run --quiet --locked --profile fuzz --package xtask -- fuzz-excerpts --output $(FUZZ_OUTPUT) $(FUZZ_ARGUMENTS)

fuzz: $(SPEC)
	$(CARGO) run --quiet --locked --profile fuzz --package xtask -- fuzz --spec "$(SPEC)" --output $(FUZZ_OUTPUT) $(FUZZ_ARGUMENTS) $(DOCUMENTS)

miri:
	rustup toolchain install $(MIRI_TOOLCHAIN) --profile minimal --component miri --component rust-src
	$(CARGO) +$(MIRI_TOOLCHAIN) miri test --locked -p $(FFI_CRATE) --features panic-injection

check-header-import:
	xcrun swiftc -typecheck -warnings-as-errors -import-objc-header $(HEADER) ios/Checks/HeaderImport/HeaderImport.swift

check-panics:
	$(CARGO) build --release --locked -p $(FFI_CRATE) --features panic-injection --target-dir $(PANIC_BUILD)/target
	mkdir -p $(PANIC_BUILD)/include
	cp $(HEADER) $(PANIC_BUILD)/include/
	printf 'module CRorkMarkdown {\n    header "rork_markdown.h"\n    export *\n}\n' > $(PANIC_BUILD)/include/module.modulemap
	xcrun swiftc -O -swift-version 6 -warnings-as-errors -I $(PANIC_BUILD)/include $(PANIC_CHECKS)/PanicChecks.swift $(PANIC_CHECKS)/DocumentLayoutPanicChecks.swift $(PANIC_CHECKS)/CollectionLayoutPanicChecks.swift $(PANIC_CHECKS)/EndFollowerPanicChecks.swift $(PANIC_CHECKS)/main.swift $(PANIC_BUILD)/target/release/librork_markdown_ffi.a -o $(PANIC_BUILD)/panic-checks
	$(PANIC_BUILD)/panic-checks

check-abi-build: xcframework
	mkdir -p $(STREAM_BUILD)
	$(SIMULATOR_SWIFTC) -warnings-as-errors -I $(SIMULATOR_SLICE)/Headers $(STREAM_CHECKS)/main.swift $(STREAM_CHECKS)/StreamTranscript.swift $(STREAM_CHECKS)/DocumentAppends.swift $(SIMULATOR_SLICE)/librork_markdown.a -o $(STREAM_BUILD)/stream-checks
	$(CARGO) run --quiet --release --locked -p rork-markdown-benchmark --bin transcript -- $(STREAM_DOCUMENTS) > $(STREAM_BUILD)/rust.txt

check-abi: check-abi-build
	xcrun simctl bootstatus $(SIMULATOR) -b
	xcrun simctl spawn $(SIMULATOR) $(CURDIR)/$(STREAM_BUILD)/stream-checks $(addprefix $(CURDIR)/,$(STREAM_DOCUMENTS)) > $(STREAM_BUILD)/swift.txt
	@cmp -s $(STREAM_BUILD)/rust.txt $(STREAM_BUILD)/swift.txt || { diff $(STREAM_BUILD)/rust.txt $(STREAM_BUILD)/swift.txt | head -40; echo "The Swift program's transcript in $(STREAM_BUILD)/swift.txt differs from the Rust one in $(STREAM_BUILD)/rust.txt." >&2; exit 1; }
	@echo "The Swift program's transcript of $(words $(STREAM_DOCUMENTS)) documents matches the Rust one."

check-link-build: xcframework
	rm -rf $(LINK_CHECK_BUILD)/CNeighbor.xcframework $(LINK_CHECK_BUILD)/headers
	mkdir -p $(LINK_CHECK_BUILD)/headers/CNeighbor
	$(CBINDGEN) --quiet --lang c --crate $(NEIGHBOR_CRATE) --output $(LINK_CHECK_BUILD)/headers/CNeighbor/neighbor.h
	printf 'module CNeighbor {\n    header "neighbor.h"\n    export *\n}\n' > $(LINK_CHECK_BUILD)/headers/CNeighbor/module.modulemap
	IPHONEOS_DEPLOYMENT_TARGET=26.0 $(CARGO) build --quiet --release --locked -p $(NEIGHBOR_CRATE) $(foreach target,aarch64-apple-ios $(SIMULATOR_RUST_TARGET) x86_64-apple-ios aarch64-apple-ios-macabi x86_64-apple-ios-macabi,--target $(target)) --target-dir $(LINK_CHECK_BUILD)/target
	mkdir -p $(LINK_CHECK_BUILD)/simulator $(LINK_CHECK_BUILD)/catalyst
	lipo -create $(LINK_CHECK_BUILD)/target/$(SIMULATOR_RUST_TARGET)/$(NEIGHBOR_LIBRARY) $(LINK_CHECK_BUILD)/target/x86_64-apple-ios/$(NEIGHBOR_LIBRARY) -output $(LINK_CHECK_BUILD)/simulator/$(notdir $(NEIGHBOR_LIBRARY))
	lipo -create $(LINK_CHECK_BUILD)/target/aarch64-apple-ios-macabi/$(NEIGHBOR_LIBRARY) $(LINK_CHECK_BUILD)/target/x86_64-apple-ios-macabi/$(NEIGHBOR_LIBRARY) -output $(LINK_CHECK_BUILD)/catalyst/$(notdir $(NEIGHBOR_LIBRARY))
	xcodebuild -create-xcframework $(foreach library,target/aarch64-apple-ios/$(NEIGHBOR_LIBRARY) simulator/$(notdir $(NEIGHBOR_LIBRARY)) catalyst/$(notdir $(NEIGHBOR_LIBRARY)),-library $(LINK_CHECK_BUILD)/$(library) -headers $(LINK_CHECK_BUILD)/headers) -output $(LINK_CHECK_BUILD)/CNeighbor.xcframework > /dev/null
	xcodebuild build -quiet -project $(LINK_CHECK_PROJECT) -scheme RorkMarkdownLinkCheck -configuration Release -destination 'generic/platform=iOS' -derivedDataPath $(LINK_CHECK_BUILD)/xcode CODE_SIGNING_ALLOWED=NO
	xcodebuild build -quiet -project $(LINK_CHECK_PROJECT) -scheme RorkMarkdownLinkCheck -configuration Release -destination 'generic/platform=iOS Simulator' -derivedDataPath $(LINK_CHECK_BUILD)/xcode
	xcodebuild build -quiet -project $(LINK_CHECK_PROJECT) -scheme RorkMarkdownLinkCheck -configuration Release -destination 'generic/platform=macOS,variant=Mac Catalyst' -derivedDataPath $(LINK_CHECK_BUILD)/xcode CODE_SIGNING_ALLOWED=NO
	@for binary in $(LINK_CHECK_BINARIES); do for arch in $$(lipo -archs $$binary); do count=$$(nm -m -arch $$arch $$binary | grep -c ' _rust_eh_personality$$'); [ $$count -eq 2 ] || { echo "The $$arch code in $$binary does not hold a Rust personality routine for each library, so the core shares the other library's Rust runtime." >&2; exit 1; }; done; done

check-link: check-link-build
	xcrun simctl bootstatus $(SIMULATOR) -b
	xcrun simctl install $(SIMULATOR) $(LINK_CHECK_APP)
	date '+%Y-%m-%d %H:%M:%S' > $(LINK_CHECK_BUILD)/launched.txt
	: > $(LINK_CHECK_BUILD)/outcome.txt
	xcrun simctl launch --console-pty --terminate-running-process $(SIMULATOR) $(LINK_CHECK_BUNDLE) > $(LINK_CHECK_BUILD)/launch.txt
	container=$$(xcrun simctl get_app_container $(SIMULATOR) $(LINK_CHECK_BUNDLE) data) && find "$$container/$(LINK_CHECK_OUTCOME)" -newer $(LINK_CHECK_BUILD)/launched.txt -exec cat {} + > $(LINK_CHECK_BUILD)/outcome.txt 2>/dev/null || true
	@grep -q '^LINK-CHECK passed' $(LINK_CHECK_BUILD)/outcome.txt || { cat $(LINK_CHECK_BUILD)/outcome.txt $(LINK_CHECK_BUILD)/launch.txt >&2; reports=$$(find $(HOME)/Library/Logs/DiagnosticReports -name 'RorkMarkdownLinkCheck*' -newer $(LINK_CHECK_APP) 2>/dev/null); [ -z "$$reports" ] || head -n 60 "$$(ls -t $$reports | head -1)" >&2; xcrun simctl spawn $(SIMULATOR) log show --info --style compact --start "$$(cat $(LINK_CHECK_BUILD)/launched.txt)" --predicate '$(LINK_CHECK_LOG)' >&2 || true; echo "The app in $(LINK_CHECK_APP) did not pass. The outcome it wrote to $(LINK_CHECK_OUTCOME) in its data container during this launch and its output are above, followed by the start of its crash report if this build of the app crashed, and then by what the simulator logged about the app from its launch, including how it exited." >&2; exit 1; }
	@cat $(LINK_CHECK_BUILD)/outcome.txt

install-ndk:
	mise exec -- android/scripts/install-sdk-packages.sh ndk

maven-repository: install-ndk
	rm -rf $(MAVEN_REPOSITORY)
	$(GRADLE) publish -Pversion=$(RELEASE_VERSION)

android-release-archive: maven-repository
	rm -f $(ANDROID_ARCHIVE)
	cd $(MAVEN_REPOSITORY) && zip -q -r -X "$(CURDIR)/$(ANDROID_ARCHIVE)" . -x '*/maven-metadata.xml*'

check-android-release: android-release-archive
	mise exec -- android/scripts/check-release.sh "$(RELEASE_VERSION)" $(ANDROID_ARCHIVE)

check-android-signing: android-release-archive
	android/scripts/check-signing.sh $(ANDROID_ARCHIVE)

check-android: maven-repository
	$(CARGO) build -p $(FFI_CRATE) --locked $(addprefix --target ,$(ANDROID_RUST_TARGETS))
	$(GRADLE) build :dokkaGenerateHtml
	scripts/check-build-paths.sh $(MAVEN_REPOSITORY)
	scripts/check-android-library.sh $(ANDROID_AAR)

demo-android: install-ndk
	$(GRADLE) :demo:installRelease

benchmark-android: install-ndk
	$(GRADLE) :benchmark:assembleRelease
	android/scripts/benchmark.sh $(BENCHMARK_ARGUMENTS)

test-android: DEVICES = $(if $(ANDROID_VERSION),android$(ANDROID_VERSION),emulators)
test-android: SHARD_ARGUMENTS = $(if $(SHARD),-Pandroid.testInstrumentationRunnerArguments.shardIndex=$$(($(word 1,$(subst /, ,$(SHARD))) - 1)) -Pandroid.testInstrumentationRunnerArguments.numShards=$(word 2,$(subst /, ,$(SHARD))))
test-android:
	mise exec -- android/scripts/install-sdk-packages.sh ndk emulator
	$(GRADLE) $(if $(ANDROID_MODULE),:$(ANDROID_MODULE):)$(DEVICES)GroupDebugAndroidTest -PcoreAbi=$(EMULATOR_ABI) $(SHARD_ARGUMENTS) --continue

test-newest-compose:
	mise exec -- android/scripts/install-sdk-packages.sh ndk emulator
	$(GRADLE) :demo:api36DebugAndroidTest -PcoreAbi=$(EMULATOR_ABI)
	$(GRADLE) :rork-markdown-compose:api36DebugAndroidTest -PcoreAbi=$(EMULATOR_ABI) -PnewestCompose

check: lint check-rust test-layout-release check-header-import check-panics check-android test-android test-check-swift test check-abi check-link docs-site
