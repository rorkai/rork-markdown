SWIFT := xcrun swift
SWIFT_FORMAT := xcrun swift-format
TOOLS_PACKAGE ?= Tools
TOOLS_BUILD ?= $(TOOLS_PACKAGE)/.build
TOOLS = $(SWIFT) run --quiet --package-path "$(TOOLS_PACKAGE)" --scratch-path "$(TOOLS_BUILD)"
SWIFT_SOURCES := Package.swift Sources Tests Tools/Package.swift Tools/Sources Tools/Tests
SCHEME := rork-markdown
DERIVED_DATA := .build/xcode
NEWEST_IPHONE = $(shell xcrun simctl list devices available iPhone | grep -Eo '[0-9A-F]{8}-([0-9A-F]{4}-){3}[0-9A-F]{12}' | tail -1)
DESTINATION ?= platform=iOS Simulator,id=$(NEWEST_IPHONE)
ROOT ?= .
REVISIONS ?= origin/main..HEAD

.PHONY: setup format lint check-message check-commits test-tools build test docs check

setup:
	$(SWIFT) build --package-path Tools
	git config core.hooksPath .githooks

format:
	$(SWIFT_FORMAT) format --in-place --recursive --parallel $(SWIFT_SOURCES)

lint:
	cd "$(ROOT)" && $(SWIFT_FORMAT) lint --strict --recursive --parallel $(SWIFT_SOURCES)
	$(TOOLS) check-swift --root "$(ROOT)"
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

check: lint test-tools test docs
