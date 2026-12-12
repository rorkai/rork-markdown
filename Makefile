SWIFT := xcrun swift
SWIFT_FORMAT := xcrun swift-format
CHECK_SWIFT_PACKAGE ?= ios/CheckSwift
CHECK_SWIFT_BUILD ?= $(CHECK_SWIFT_PACKAGE)/.build
CHECK_SWIFT = $(SWIFT) run --quiet --package-path "$(CHECK_SWIFT_PACKAGE)" --scratch-path "$(CHECK_SWIFT_BUILD)" check-swift
SWIFT_SOURCES := Package.swift ios
SCHEME := rork-markdown
DERIVED_DATA := .build/xcode
NEWEST_IPHONE = $(shell xcrun simctl list devices available iPhone | grep -Eo '[0-9A-F]{8}-([0-9A-F]{4}-){3}[0-9A-F]{12}' | tail -1)
DESTINATION ?= platform=iOS Simulator,id=$(NEWEST_IPHONE)
ROOT ?= .
REVISIONS ?= origin/main..HEAD
CARGO := cargo
XTASK_MANIFEST ?= Cargo.toml
XTASK = $(CARGO) run --quiet --locked --manifest-path "$(XTASK_MANIFEST)" --package xtask --
CBINDGEN ?= mise exec -- cbindgen
GRADLE := mise exec -- android/gradlew --project-dir android
FFI_CRATE := rork-markdown-ffi
HEADER := crates/$(FFI_CRATE)/include/rork_markdown.h
CBINDGEN_ARGUMENTS = --config crates/$(FFI_CRATE)/cbindgen.toml --crate $(FFI_CRATE)
STUB_CRATE := rork-markdown-stub
STUB_DECLARATIONS = $(CBINDGEN) --quiet --config crates/$(STUB_CRATE)/cbindgen.toml
PANIC_BUILD := .build/panics
PANIC_CHECKS := ios/PanicChecks
STREAM_CHECKS := ios/StreamChecks
STREAM_BUILD := .build/stream
SIMULATOR_RUST_TARGET := aarch64-apple-ios-sim
SIMULATOR_SWIFTC = xcrun --sdk iphonesimulator swiftc -target arm64-apple-ios26.0-simulator -O -swift-version 6 -package-name rork_markdown -enable-upcoming-feature ExistentialAny -enable-upcoming-feature InternalImportsByDefault -enable-upcoming-feature MemberImportVisibility
DOCUMENTS = $(sort $(wildcard fixtures/documents/*.md))
SPEC := .build/spec/commonmark-0.31.2.txt
SPEC_URL := https://raw.githubusercontent.com/commonmark/commonmark-spec/0.31.2/spec.txt
SPEC_SHA256 := 257c41ad946f7a1414a499aca402a1aa8fdac3678532266611348c1cf54f4b80
BENCHMARK_PROJECT := ios/Benchmark/Benchmark.xcodeproj
BENCHMARK_DATA := .build/benchmark
BENCHMARK_APP := $(BENCHMARK_DATA)/Build/Products/Release-iphonesimulator/RorkMarkdownBenchmark.app
SIMULATOR ?= $(NEWEST_IPHONE)
BENCHMARK_ARGUMENTS ?=
BENCHMARK_CORE_ARGUMENTS ?=

.PHONY: setup format lint check-message check-commits test-check-swift build test docs header fixtures documents check-rust check-spec check-stub-abi check-header-import check-panics check-abi check-android check benchmark-build benchmark benchmark-core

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

check-message:
	$(XTASK) commit-message "$(MESSAGE)"

check-commits:
	$(XTASK) commits $(REVISIONS)

test-check-swift:
	$(SWIFT) test --package-path "$(CHECK_SWIFT_PACKAGE)"

build:
	xcodebuild build -quiet -scheme $(SCHEME) -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DERIVED_DATA)

test:
	xcodebuild test -quiet -scheme $(SCHEME) -destination '$(DESTINATION)' -derivedDataPath $(DERIVED_DATA)

benchmark-build:
	xcodebuild build -quiet -project $(BENCHMARK_PROJECT) -scheme RorkMarkdownBenchmark -configuration Release -destination 'generic/platform=iOS Simulator' -derivedDataPath $(BENCHMARK_DATA)

benchmark: benchmark-build
	xcrun simctl bootstatus $(SIMULATOR) -b
	xcrun simctl install $(SIMULATOR) $(BENCHMARK_APP)
	xcrun simctl launch --console-pty --terminate-running-process $(SIMULATOR) com.example.RorkMarkdownBenchmark $(BENCHMARK_ARGUMENTS) | grep '^BENCHMARK'

benchmark-core:
	$(CARGO) run --quiet --locked --release --package rork-markdown-benchmark --bin benchmark -- $(BENCHMARK_CORE_ARGUMENTS)

docs:
	xcodebuild docbuild -quiet -scheme $(SCHEME) -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DERIVED_DATA) OTHER_DOCC_FLAGS=--warnings-as-errors

header:
	$(CBINDGEN) $(CBINDGEN_ARGUMENTS) --output $(HEADER)

fixtures:
	$(CARGO) run --quiet --locked --package rork-markdown-oracle --bin fixtures

documents:
	$(CARGO) run --quiet --locked --package rork-markdown-benchmark --bin documents

check-rust: check-stub-abi check-spec
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	$(CARGO) clippy -p $(STUB_CRATE) --all-targets --locked --features panic-injection -- -D warnings
	$(CARGO) clippy -p $(FFI_CRATE) --all-targets --locked --features panic-injection -- -D warnings
	$(CARGO) test --workspace --locked
	@expected=$$(mktemp) && trap 'rm -f "$$expected"' EXIT && $(CBINDGEN) $(CBINDGEN_ARGUMENTS) --output "$$expected" && cmp -s "$$expected" $(HEADER) || { echo "$(HEADER) does not match the FFI crate. Run make header and commit the result." >&2; exit 1; }

$(SPEC):
	mkdir -p $(@D)
	curl --fail --silent --show-error --location --output "$@" "$(SPEC_URL)"

check-spec: $(SPEC)
	@echo "$(SPEC_SHA256)  $(SPEC)" | shasum -a 256 --check --status || { rm -f "$(SPEC)"; echo "$(SPEC) did not match the pinned CommonMark spec, so it was removed. Run make check-spec again to download it." >&2; exit 1; }
	$(XTASK) spec "$(SPEC)"

check-stub-abi:
	@ffi=$$(mktemp) && stub=$$(mktemp) && trap 'rm -f "$$ffi" "$$stub"' EXIT && $(STUB_DECLARATIONS) --crate $(FFI_CRATE) --output "$$ffi" && $(STUB_DECLARATIONS) --crate $(STUB_CRATE) --output "$$stub" && diff -u "$$ffi" "$$stub" || { echo "The exports or constants of crates/$(STUB_CRATE) differ from the C ABI in $(HEADER). Give the stub the same declarations as the FFI crate." >&2; exit 1; }

check-header-import:
	xcrun swiftc -typecheck -warnings-as-errors -import-objc-header $(HEADER) ios/HeaderImport/HeaderImport.swift

check-panics:
	$(CARGO) build --release --locked -p $(FFI_CRATE) --features panic-injection --target-dir $(PANIC_BUILD)/target
	mkdir -p $(PANIC_BUILD)/include
	cp $(HEADER) $(PANIC_BUILD)/include/
	printf 'module CRorkMarkdown {\n    header "rork_markdown.h"\n    export *\n}\n' > $(PANIC_BUILD)/include/module.modulemap
	xcrun swiftc -O -swift-version 6 -warnings-as-errors -I $(PANIC_BUILD)/include $(PANIC_CHECKS)/PanicChecks.swift $(PANIC_CHECKS)/main.swift $(PANIC_BUILD)/target/release/librork_markdown_ffi.a -o $(PANIC_BUILD)/panic-checks
	$(PANIC_BUILD)/panic-checks

check-abi:
	$(CARGO) build --release --locked -p $(FFI_CRATE) --target $(SIMULATOR_RUST_TARGET) --target-dir $(STREAM_BUILD)/target
	mkdir -p $(STREAM_BUILD)/include
	cp $(HEADER) $(STREAM_BUILD)/include/
	printf 'module CRorkMarkdown {\n    header "rork_markdown.h"\n    export *\n}\n' > $(STREAM_BUILD)/include/module.modulemap
	$(SIMULATOR_SWIFTC) -parse-as-library -module-name RorkMarkdown -emit-module -emit-module-path $(STREAM_BUILD)/RorkMarkdown.swiftmodule -emit-library -static -o $(STREAM_BUILD)/libRorkMarkdown.a $(shell find ios/RorkMarkdown -name '*.swift')
	$(SIMULATOR_SWIFTC) -warnings-as-errors -I $(STREAM_BUILD) -I $(STREAM_BUILD)/include $(STREAM_CHECKS)/main.swift $(STREAM_CHECKS)/StreamTranscript.swift ios/RorkMarkdownTests/PatchTranscript.swift $(STREAM_BUILD)/libRorkMarkdown.a $(STREAM_BUILD)/target/$(SIMULATOR_RUST_TARGET)/release/librork_markdown_ffi.a -o $(STREAM_BUILD)/stream-checks
	$(CARGO) run --quiet --release --locked -p rork-markdown-benchmark --bin transcript -- $(DOCUMENTS) > $(STREAM_BUILD)/rust.txt
	xcrun simctl bootstatus $(SIMULATOR) -b
	xcrun simctl spawn $(SIMULATOR) $(CURDIR)/$(STREAM_BUILD)/stream-checks $(addprefix $(CURDIR)/,$(DOCUMENTS)) > $(STREAM_BUILD)/swift.txt
	@cmp -s $(STREAM_BUILD)/rust.txt $(STREAM_BUILD)/swift.txt || { diff $(STREAM_BUILD)/rust.txt $(STREAM_BUILD)/swift.txt | head -40; echo "The Swift program's transcript in $(STREAM_BUILD)/swift.txt differs from the Rust one in $(STREAM_BUILD)/rust.txt." >&2; exit 1; }
	@echo "The Swift program's transcript of $(words $(DOCUMENTS)) documents matches the Rust one."

check-android:
	$(GRADLE) build

check: lint check-rust check-header-import check-panics check-android test-check-swift test check-abi docs
