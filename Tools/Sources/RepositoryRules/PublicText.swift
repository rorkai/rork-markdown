import Foundation

/// The rules that keep private context out of a public repository.
///
/// `problems(in:)` applies to every tracked file, its path, and commit and pull request text, read
/// as written, before any markup is removed. `authorshipProblems(in:)` applies only to commit
/// messages and pull request text, where the work is presented as the author's own.
package enum PublicText {
    /// The files that spell out what these rules reject, which are this file and its tests.
    package static let exemptPaths: Set<String> = [
        "Tools/Sources/RepositoryRules/PublicText.swift",
        "Tools/Tests/RepositoryRulesTests/PublicTextTests.swift",
    ]

    /// Returns a message for each public-text rule the line breaks, or an empty array.
    package static func problems(in line: String) -> [String] {
        var problems: [String] = []
        if namesTheCompany(line) {
            problems.append(
                "The company name appears only as part of the package name. Name the library, the "
                    + "public project or the behaviour instead."
            )
        }
        if linksIntoPrivateWorkspace(line) {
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
            line.ranges(
                of: #/rorkai/(?:rork-markdown|enriched-markdown-ios)\b/#.wordBoundaryKind(.simple)
            ),
            line.ranges(of: /rork-markdown[\w-]*/),
            line.ranges(of: /RorkMarkdown\w*/),
        ]
        .flatMap { $0 }
        return line.ranges(of: /rork(?:ai)?/.ignoresCase()).contains { name in
            isWholeName(name, in: line)
                && !allowed.contains {
                    $0.lowerBound <= name.lowerBound && name.upperBound <= $0.upperBound
                }
        }
    }

    private static func isWholeName(_ range: Range<String.Index>, in line: String) -> Bool {
        let first = line[range.lowerBound]
        let last = line[line.index(before: range.upperBound)]
        let startsName =
            range.lowerBound == line.startIndex
            || isComponentBoundary(between: line[line.index(before: range.lowerBound)], and: first)
        let endsName =
            range.upperBound == line.endIndex
            || isComponentBoundary(between: last, and: line[range.upperBound])
        return startsName && endsName
    }

    private static func isComponentBoundary(between previous: Character, and next: Character)
        -> Bool
    {
        !previous.isLetter || !next.isLetter || (previous.isLowercase && next.isUppercase)
    }

    private static func linksIntoPrivateWorkspace(_ line: String) -> Bool {
        line.matches(of: linkCandidate).contains { match in
            var link = String(match.output)
            while let last = link.last, ".,;:!?".contains(last) {
                link.removeLast()
            }
            if !link.contains("://") {
                link = "https://" + link
            }
            guard let url = URL(string: link), let host = url.host?.lowercased() else {
                return false
            }
            return isPrivateWorkspace(host: host, path: url.pathComponents.filter { $0 != "/" })
        }
    }

    private static var linkCandidate: Regex<Substring> {
        #/(?i)(?:\b[a-z][a-z0-9+.-]*://)?\b(?:[a-z0-9-]+\.)+[a-z]{2,}(?::[0-9]+)?(?:/[^\s<>"'`)\]]*)?/#
            .wordBoundaryKind(.simple)
    }

    private static func isPrivateWorkspace(host: String, path: [String]) -> Bool {
        let first = path.first?.lowercased() ?? ""
        let site = host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
        func subdomain(of domain: String) -> String? {
            host.hasSuffix("." + domain) ? String(host.dropLast(domain.count + 1)) : nil
        }
        if let name = subdomain(of: "slack.com") {
            return !["api", "docs", "status", "www"].contains(name)
        }
        if let name = subdomain(of: "sentry.io") {
            return !["blog", "develop", "docs", "open", "status", "www"].contains(name)
        }
        if let name = subdomain(of: "datadoghq.com") ?? subdomain(of: "datadoghq.eu") {
            return !["docs", "www"].contains(name)
        }
        if subdomain(of: "atlassian.net") != nil || subdomain(of: "notion.site") != nil {
            return true
        }
        switch site {
        case "slack.com":
            return ["app_redirect", "archives", "client"].contains(first)
        case "sentry.io":
            return first == "organizations"
        case "notion.so":
            return path.joined(separator: "/").contains(/[0-9a-f]{32}/)
        case "linear.app":
            return !first.isEmpty && !linearPublicPages.contains(first)
        case "docs.google.com", "drive.google.com":
            return !path.isEmpty
        case "figma.com":
            return ["board", "deck", "design", "file", "files", "proto", "slides"].contains(first)
        case "loom.com":
            return first == "share"
        case "zoom.us":
            return ["j", "my", "rec", "s", "w"].contains(first)
        case "app.posthog.com", "eu.posthog.com", "us.posthog.com":
            return first == "project"
        case "app.axiom.co":
            return true
        case "chatgpt.com", "chat.openai.com":
            return first == "c" || (first == "g" && path.dropFirst(2).first == "c")
        case "claude.ai":
            return ["chat", "project"].contains(first)
        default:
            return host.hasSuffix(".zoom.us") && ["j", "my", "rec", "s", "w"].contains(first)
        }
    }

    private static let linearPublicPages: Set<String> = [
        "about", "blog", "brand", "careers", "changelog", "contact", "customers", "developers",
        "docs",
        "download", "features", "homepage", "integrations", "login", "method", "now", "pricing",
        "privacy", "readme", "security", "signup", "terms",
    ]

    private static var homeDirectory: Regex<Substring> {
        #/(?:^|[^\w.~/-]|file://)(?:/Users|/home)/[^/\s]+|(?:^|[^\w])[A-Za-z]:\\Users\\[^\\\s]+/#
    }

    private static var agentThread: Regex<Substring> {
        #/\bthr_[a-z0-9]{6,}\b|@thread:|(?i)\bcodex:///#
            .wordBoundaryKind(.simple)
    }

    private static var toolCredit: Regex<Substring> {
        #/(?i)co-authored-by:.*\b(?:claude|codex|copilot|cursor|chatgpt|gpt|gemini|devin|anthropic|openai)\b|generated (?:with|by)\b.*\b(?:claude|codex|copilot|cursor|chatgpt|gpt|gemini|devin|ai)\b|noreply@anthropic\.com/#
            .wordBoundaryKind(.simple)
    }

    private static var requestPhrase: Regex<Substring> {
        #/(?i)\b(?:as (?:you |they |we )?(?:requested|asked|instructed|discussed|agreed)(?=\s*(?:[.,;:!?)]|$|(?:by|with|earlier|before|offline|yesterday|today)\b|in (?:the|our) (?:call|meeting|chat|thread|sync|standup)\b))|at the request of|on behalf of|per (?:our|the|your) (?:conversation|discussion|chat|thread|request)|(?:the )?user (?:asked|requested|wanted)|you asked|I was asked)\b/#
            .wordBoundaryKind(.simple)
    }
}
