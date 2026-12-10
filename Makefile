SWIFT := xcrun swift
SWIFT_FORMAT := xcrun swift-format
TOOLS_PACKAGE ?= Tools
TOOLS_BUILD ?= $(TOOLS_PACKAGE)/.build
TOOLS = $(SWIFT) run --quiet --package-path "$(TOOLS_PACKAGE)" --scratch-path "$(TOOLS_BUILD)"
SWIFT_SOURCES := Package.swift Sources Tests Tools/Package.swift Tools/Sources Tools/Tests crates/rork-markdown-ffi/swift
SCHEME := rork-markdown
DERIVED_DATA := .build/xcode
NEWEST_IPHONE = $(shell xcrun simctl list devices available iPhone | grep -Eo '[0-9A-F]{8}-([0-9A-F]{4}-){3}[0-9A-F]{12}' | tail -1)
DESTINATION ?= platform=iOS Simulator,id=$(NEWEST_IPHONE)
ROOT ?= .
REVISIONS ?= origin/main..HEAD
CARGO := cargo
CBINDGEN ?= cbindgen
CBINDGEN_VERSION := 0.29.4
FFI_CRATE := rork-markdown-ffi
HEADER := crates/$(FFI_CRATE)/include/rork_markdown.h
CBINDGEN_ARGUMENTS = --config crates/$(FFI_CRATE)/cbindgen.toml --crate $(FFI_CRATE)

.PHONY: setup format lint check-message check-commits test-tools build test docs check-cbindgen header check-rust check-header-import check

setup:
	$(SWIFT) build --package-path Tools
	git config core.hooksPath .githooks

format:
	$(SWIFT_FORMAT) format --in-place --recursive --parallel $(SWIFT_SOURCES)

lint:
	cd "$(ROOT)" && $(SWIFT_FORMAT) lint --strict --recursive --parallel $(SWIFT_SOURCES)
	$(TOOLS) check-swift --root "$(ROOT)"
	$(TOOLS) check-rust-source --root "$(ROOT)"
	$(TOOLS) check-text markdown --root "$(ROOT)"

check-message:
	$(TOOLS) check-text commit-message "$(MESSAGE)"

check-commits:
	$(TOOLS) check-text commits $(REVISIONS)

test-tools:
	$(SWIFT) test --package-path Tools

build:
	xcodebuild build -quiet -scheme $(SCHEME) -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DERIVED_DATA)

test:
	xcodebuild test -quiet -scheme $(SCHEME) -destination '$(DESTINATION)' -derivedDataPath $(DERIVED_DATA)

docs:
	xcodebuild docbuild -quiet -scheme $(SCHEME) -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DERIVED_DATA) OTHER_DOCC_FLAGS=--warnings-as-errors

check-cbindgen:
	@test "$$("$(CBINDGEN)" --version)" = "cbindgen $(CBINDGEN_VERSION)" || { echo "The header needs cbindgen $(CBINDGEN_VERSION). Install it with cargo install --locked cbindgen --version $(CBINDGEN_VERSION)." >&2; exit 1; }

header: check-cbindgen
	"$(CBINDGEN)" $(CBINDGEN_ARGUMENTS) --output $(HEADER)

check-rust: check-cbindgen
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	$(CARGO) test --workspace --locked
	@expected=$$(mktemp) && trap 'rm -f "$$expected"' EXIT && "$(CBINDGEN)" $(CBINDGEN_ARGUMENTS) --output "$$expected" && cmp -s "$$expected" $(HEADER) || { echo "$(HEADER) does not match the FFI crate. Run make header and commit the result." >&2; exit 1; }

check-header-import:
	xcrun swiftc -typecheck -warnings-as-errors -import-objc-header $(HEADER) crates/$(FFI_CRATE)/swift/HeaderImport.swift

check: lint check-rust check-header-import test-tools test docs
