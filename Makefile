SWIFT := xcrun swift
SWIFT_FORMAT := xcrun swift-format
TOOLS := $(SWIFT) run --quiet --package-path Tools
SWIFT_SOURCES := Package.swift Sources Tests Tools/Package.swift Tools/Sources
SCHEME := rork-markdown
DERIVED_DATA := .build/xcode
NEWEST_IPHONE = $(shell xcrun simctl list devices available iPhone | grep -Eo '[0-9A-F]{8}-([0-9A-F]{4}-){3}[0-9A-F]{12}' | tail -1)
DESTINATION ?= platform=iOS Simulator,id=$(NEWEST_IPHONE)

.PHONY: setup format lint build test docs check

setup:
	git config core.hooksPath .githooks
	$(SWIFT) build --package-path Tools

format:
	$(SWIFT_FORMAT) format --in-place --recursive --parallel $(SWIFT_SOURCES)

lint:
	$(SWIFT_FORMAT) lint --strict --recursive --parallel $(SWIFT_SOURCES)
	$(TOOLS) check-swift
	$(TOOLS) check-text all

build:
	xcodebuild build -quiet -scheme $(SCHEME) -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DERIVED_DATA)

test:
	xcodebuild test -quiet -scheme $(SCHEME) -destination '$(DESTINATION)' -derivedDataPath $(DERIVED_DATA)

docs:
	xcodebuild docbuild -quiet -scheme $(SCHEME) -destination 'generic/platform=iOS Simulator' -derivedDataPath $(DERIVED_DATA) OTHER_DOCC_FLAGS=--warnings-as-errors

check: lint test docs
