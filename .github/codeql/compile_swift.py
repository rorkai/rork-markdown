import os
import re
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

developer = Path(os.environ["DEVELOPER_DIR"])
toolchain = developer / "Toolchains/XcodeDefault.xctoolchain/usr"
temporary = Path(os.environ["RUNNER_TEMP"])
modules = temporary / "modules"
modules.mkdir(exist_ok=True)
checker = "ios/Tools/CheckSwift"
swift_syntax = Path(checker, ".build/checkouts/swift-syntax/Sources")
swift_6 = ["-swift-version", "6"]
for feature in ["ExistentialAny", "InternalImportsByDefault", "MemberImportVisibility"]:
    swift_6 += ["-enable-upcoming-feature", feature]


def package():
    manifest("Manifest", ".")
    library()
    tests()


def package_apps_and_checker():
    manifest("Manifest", ".")
    at_once(ios_targets, checker_targets)


def ios_targets():
    library()
    at_once(tests_before_benchmark, demo)


def tests_before_benchmark():
    tests()
    benchmark()


def at_once(*tasks):
    with ThreadPoolExecutor() as pool:
        for task in [pool.submit(task) for task in tasks]:
            task.result()


def library():
    for file in ["crates/rork-markdown-ffi/include/rork_markdown.h", "ios/Sources/CRorkMarkdown/module.modulemap"]:
        (modules / Path(file).name).write_bytes(Path(file).read_bytes())
    resources = temporary / "Resources.swift"
    resources.write_text("import Foundation\nextension Bundle { static let module = Bundle.main }\n")
    ios_module_in_parts("RorkMarkdown", resources, *sources("ios/Sources/RorkMarkdown"))
    ios_module_in_parts("RorkMarkdownScrollView", *sources("ios/Sources/RorkMarkdownScrollView"))


def tests():
    ios_module_in_parts("RorkMarkdownTests", *sources("ios/Tests/RorkMarkdownTests"))


def benchmark():
    ios_module("RorkMarkdownBenchmark", *sources("ios/Benchmark"), "ios/Checks/StreamChecks/DocumentAppends.swift",
               "ios/Tests/RorkMarkdownTests/StreamedDocument.swift", "ios/Tests/RorkMarkdownTests/TestDocument.swift")


def demo():
    ios_module("RorkMarkdownDemo", *sources("ios/Demo"))


def checker_targets():
    manifest("CheckerManifest", checker)
    for name in ["RepositoryRules", "SwiftRules"]:
        checker_module(name, "-parse-as-library", *sources(f"{checker}/Sources/{name}"))
    checker_module("check_swift", *sources(f"{checker}/Sources/check-swift"))
    checker_module("SwiftRulesTests", "-parse-as-library", *sources(f"{checker}/Tests"))


def parser_interfaces():
    subprocess.run([toolchain / "bin/swift", "package", "--package-path", checker, "resolve"], check=True)
    binaries = temporary / "parser"
    binaries.mkdir()
    for name in ["SwiftSyntax", "SwiftParser"]:
        files = [file for file in (swift_syntax / name).rglob("*.swift") if ".docc/" not in str(file)]
        mac(name, "-I", binaries, "-emit-module", "-emit-module-path", binaries / f"{name}.swiftmodule",
            "-enable-library-evolution", "-emit-module-interface-path", modules / f"{name}.swiftinterface",
            "-whole-module-optimization", "-parse-as-library", "-swift-version", "5", "-package-name", "swift_syntax",
            *files)


def sources(folder):
    files = subprocess.check_output(["git", "ls-files", "-z", f"{folder}/*.swift"], text=True).split("\0")[:-1]
    return sorted(files, key=has_macro_that_adds_declarations)


def has_macro_that_adds_declarations(file):
    return re.search(r"@(Observable|Test)\b", Path(file).read_text()) is not None


def manifest(name, folder):
    mac(name, *module_output(name), "-swift-version", "6", "-package-description-version", "6.2.0",
        "-I", toolchain / "lib/swift/pm/ManifestAPI", f"{folder}/Package.swift")


def checker_module(name, *arguments):
    mac(name, *module_output(name), *swift_6, "-package-name", "checkswift", *arguments)


def mac(name, *arguments):
    swiftc("MacOSX", name, "-target", "arm64-apple-macos15.0",
           "-I", swift_syntax / "_SwiftSyntaxCShims/include", *arguments)


def ios_module(name, *arguments):
    ios(name, *module_output(name), *arguments)


def ios_module_in_parts(name, *files):
    ios(name, "-typecheck", "-enable-batch-mode", "-driver-batch-count", "3", "-j", "3", "-parse-as-library", *files)
    ios_module(name, "-Xfrontend", "-experimental-skip-all-function-bodies", "-parse-as-library", *files)


def ios(name, *arguments):
    swiftc("iPhoneSimulator", name, *swift_6, "-target", "arm64-apple-ios26.0-simulator",
           "-package-name", "rork_markdown", *arguments)


def module_output(name):
    return ["-whole-module-optimization", "-enable-testing", "-emit-module",
            "-emit-module-path", modules / f"{name}.swiftmodule"]


def swiftc(platform, name, *arguments):
    start = time.monotonic()
    root = developer / f"Platforms/{platform}.platform/Developer"
    result = subprocess.run([
        toolchain / "bin/swiftc", "-module-name", name, "-D", "DEBUG", "-disable-sandbox",
        "-sdk", root / f"SDKs/{platform}.sdk", "-F", root / "Library/Frameworks", "-I", root / "usr/lib",
        "-plugin-path", toolchain / "lib/swift/host/plugins/testing",
        "-module-cache-path", temporary / "module-cache", *arguments, "-I", modules,
    ])
    if result.returncode:
        raise SystemExit(f"swiftc could not compile {name}. Its settings and files are in {__file__}.")
    print(f"{name} took {time.monotonic() - start:.0f} s.", flush=True)
