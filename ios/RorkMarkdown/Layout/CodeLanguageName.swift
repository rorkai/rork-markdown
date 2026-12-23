import Foundation

/// The names that people know languages by, for the words that code blocks give after their fence.
///
/// Only the row above the code and VoiceOver use the names. Highlighters and renderers get the word
/// itself.
package enum CodeLanguageName {
    /// Returns the name to show for the language of a code block.
    ///
    /// The case of the word does not matter, so `Swift` and `swift` both show as "Swift".
    ///
    /// - Parameter word: The word that the info string of the block starts with.
    /// - Returns: The name of the language, or `word` itself if the language is not in the list.
    package static func name(for word: String) -> String {
        names[word.lowercased()] ?? word
    }

    private static let names: [String: String] = {
        var names: [String: String] = [:]
        for (name, words) in languages {
            for word in words {
                names[word] = name
            }
        }
        return names
    }()

    private static let languages: KeyValuePairs<String, [String]> = [
        "AppleScript": ["applescript"],
        "Assembly": ["asm", "assembly"],
        "Astro": ["astro"],
        "Bash": ["bash"],
        "Batch": ["bat", "batch", "cmd"],
        "C": ["c"],
        "C#": ["c#", "cs", "csharp"],
        "C++": ["c++", "cc", "cpp", "cxx", "hpp"],
        "Clojure": ["clj", "clojure"],
        "CMake": ["cmake"],
        "CoffeeScript": ["coffee", "coffeescript"],
        "Console": ["console"],
        "CSS": ["css"],
        "CSV": ["csv"],
        "Dart": ["dart"],
        "Diff": ["diff", "patch"],
        "Dockerfile": ["docker", "dockerfile"],
        "Elixir": ["elixir", "ex", "exs"],
        "Elm": ["elm"],
        "Erlang": ["erl", "erlang"],
        "F#": ["f#", "fs", "fsharp"],
        "Fortran": ["f90", "fortran"],
        "GLSL": ["glsl"],
        "Go": ["go", "golang"],
        "Gradle": ["gradle"],
        "GraphQL": ["gql", "graphql"],
        "Groovy": ["groovy"],
        "Haskell": ["haskell", "hs"],
        "HCL": ["hcl"],
        "HLSL": ["hlsl"],
        "HTML": ["htm", "html"],
        "HTTP": ["http"],
        "INI": ["ini"],
        "Java": ["java"],
        "JavaScript": ["cjs", "javascript", "js", "mjs"],
        "JSON": ["json"],
        "JSON5": ["json5"],
        "JSONC": ["jsonc"],
        "JSX": ["jsx"],
        "Julia": ["jl", "julia"],
        "Kotlin": ["kotlin", "kt", "kts"],
        "LaTeX": ["latex"],
        "Less": ["less"],
        "Lisp": ["lisp"],
        "Lua": ["lua"],
        "Makefile": ["make", "makefile"],
        "Markdown": ["markdown", "md"],
        "MATLAB": ["matlab"],
        "MDX": ["mdx"],
        "Mermaid": ["mermaid"],
        "Metal": ["metal"],
        "nginx": ["nginx"],
        "Nix": ["nix"],
        "Objective-C": ["objc", "objective-c", "objectivec"],
        "Objective-C++": ["mm", "objc++", "objcpp", "objective-c++"],
        "OCaml": ["ml", "ocaml"],
        "Pascal": ["pascal"],
        "Perl": ["perl", "pl"],
        "PHP": ["php"],
        "PowerShell": ["powershell", "ps1", "pwsh"],
        "Prisma": ["prisma"],
        "Protocol Buffers": ["proto", "protobuf"],
        "Python": ["py", "python", "python3"],
        "R": ["r"],
        "Ruby": ["rb", "ruby"],
        "Rust": ["rs", "rust"],
        "Sass": ["sass"],
        "Scala": ["scala"],
        "SCSS": ["scss"],
        "Shell": ["sh", "shell"],
        "Solidity": ["sol", "solidity"],
        "SQL": ["sql"],
        "Svelte": ["svelte"],
        "SVG": ["svg"],
        "Swift": ["swift"],
        "Terraform": ["terraform", "tf"],
        "TeX": ["tex"],
        "Text": ["plain", "plaintext", "text", "txt"],
        "TOML": ["toml"],
        "TSX": ["tsx"],
        "TypeScript": ["cts", "mts", "ts", "typescript"],
        "Visual Basic": ["vb"],
        "Vue": ["vue"],
        "WebAssembly": ["wasm", "wat"],
        "WGSL": ["wgsl"],
        "XML": ["xml"],
        "YAML": ["yaml", "yml"],
        "Zig": ["zig"],
        "Zsh": ["zsh"],
    ]
}
