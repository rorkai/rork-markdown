/// The rules that keep private context out of a public repository.
///
/// `problems(in:)` applies to every tracked file, its path, and commit and pull request text, read
/// as written, before any markup is removed. `authorshipProblems(in:)` applies only to commit
/// messages and pull request text, where the work is presented as the author's own.
package enum PublicText {
    /// The path of this file, which spells out the patterns it rejects.
    package static let rulesPath = "Tools/Sources/RepositoryRules/PublicText.swift"

    /// Returns a message for each public-text rule the line breaks, or an empty array.
    package static func problems(in line: String) -> [String] {
        var problems: [String] = []
        if namesTheCompany(line) {
            problems.append(
                "The company name appears only as part of the package name. Name the library, the "
                    + "public project or the behaviour instead."
            )
        }
        if privateWorkspaceLinks.contains(where: { line.contains($0) }) {
            problems.append(
                "This links into a private workspace that readers cannot open. State the fact the link "
                    + "stands for."
            )
        }
        if line.contains(homeDirectory) {
            problems.append(
                "A home directory path names someone's machine. Use a path relative to the repository."
            )
        }
        if line.contains(agentThread) {
            problems.append(
                "This refers to a private agent conversation. Describe the task and the result instead."
            )
        }
        return problems
    }

    /// Returns a message for each authorship rule the line breaks, or an empty array.
    package static func authorshipProblems(in line: String) -> [String] {
        var problems: [String] = []
        if line.contains(toolCredit) {
            problems.append(
                "The work is the author's. Remove the line that credits a tool or a model."
            )
        }
        if line.contains(requestPhrase) {
            problems.append(
                "Describe the change and why it is needed, not who asked for it or what was discussed."
            )
        }
        return problems
    }

    private static func namesTheCompany(_ line: String) -> Bool {
        let allowed = [
            line.ranges(of: #/rorkai/(?:rork-markdown|enriched-markdown-ios)\b/#),
            line.ranges(of: /rork-markdown[\w-]*/),
            line.ranges(of: /RorkMarkdown\w*/),
        ]
        .flatMap { $0 }
        return line.ranges(of: /rork/.ignoresCase()).contains { name in
            !allowed.contains {
                $0.lowerBound <= name.lowerBound && name.upperBound <= $0.upperBound
            }
        }
    }

    private static var privateWorkspaceLinks: [Regex<Substring>] {
        [
            #/(?i)\b(?!(?:api|docs|status|www)\.)[a-z0-9-]+\.slack\.com\b/#,
            #/(?i)\b(?!(?:blog|develop|docs|open|status|www)\.)[a-z0-9-]+\.sentry\.io\b/#,
            #/(?i)\bsentry\.io/organizations//#,
            #/(?i)\b[a-z0-9-]+\.atlassian\.net\b/#,
            #/(?i)\bnotion\.(?:so|site)/\S*[0-9a-f]{32}/#,
            #/(?i)\blinear\.app/[a-z0-9-]+/(?:issue|project|projects|team|view)//#,
            #/(?i)\b(?:docs|drive)\.google\.com/(?:document|drive|file|forms|presentation|spreadsheets)//#,
            #/(?i)\bfigma\.com/(?:board|deck|design|file|proto|slides)//#,
            #/(?i)\bloom\.com/share//#,
            #/(?i)\bzoom\.us/(?:j|my|rec)//#,
            #/(?i)\b(?:app|eu|us)\.posthog\.com/project//#,
            #/(?i)\bapp\.axiom\.co//#,
            #/(?i)\b(?:app|us[0-9])\.datadoghq\.(?:com|eu)//#,
        ]
    }

    private static var homeDirectory: Regex<Substring> {
        #/(?:/Users/|/home/)[^/\s]+/|[A-Za-z]:\\Users\\/#
    }

    private static var agentThread: Regex<Substring> {
        #/\bthr_[a-z0-9]{6,}\b|@thread:/#
    }

    private static var toolCredit: Regex<Substring> {
        #/(?i)co-authored-by:.*\b(?:claude|codex|copilot|cursor|chatgpt|gpt|gemini|devin|anthropic|openai)\b|generated (?:with|by)\b.*\b(?:claude|codex|copilot|cursor|chatgpt|gpt|gemini|devin|ai)\b|noreply@anthropic\.com/#
    }

    private static var requestPhrase: Regex<Substring> {
        #/(?i)\b(?:as (?:you |they |we )?(?:requested|asked|instructed|discussed|agreed)(?=\s*(?:[.,;:!?)]|$|(?:by|with|earlier|before|offline|yesterday|today)\b|in (?:the|our) (?:call|meeting|chat|thread|sync|standup)\b))|at the request of|on behalf of|per (?:our|the|your) (?:conversation|discussion|chat|thread|request)|(?:the )?user (?:asked|requested|wanted)|you asked|I was asked)\b/#
    }
}
