import SwiftSyntax

/// The rule that every declaration a client of the library can use has a doc comment.
///
/// A declaration is public when it says so, and also when it inherits public access without the
/// keyword. That covers the requirements of a public protocol, the members of a `public extension`
/// and the cases of a public enum. swift-format's documentation rule sees only the keyword, as
/// observed with Xcode 27.2 on 2026-12-09, so this rule replaces it.
enum PublicDocumentation {
    static let message =
        "This declaration is public, so it needs a doc comment that says what a caller can rely on, "
        + "as docs/Writing.md describes."

    /// Returns the public declarations in a file that have no doc comment, in source order.
    static func undocumentedDeclarations(in file: SourceFileSyntax) -> [DeclSyntax] {
        var result: [DeclSyntax] = []
        for item in file.statements {
            if let declaration = item.item.as(DeclSyntax.self) {
                visit(declaration, in: .file, into: &result)
            }
        }
        return result
    }

    private enum Scope {
        case file
        case type(isPublic: Bool)
        case enumeration(isPublic: Bool)
        case protocolBody(isPublic: Bool)
        case extensionBody(isPublic: Bool)
    }

    private static func visit(
        _ declaration: DeclSyntax,
        in scope: Scope,
        into result: inout [DeclSyntax]
    ) {
        if let conditional = declaration.as(IfConfigDeclSyntax.self) {
            for clause in conditional.clauses {
                switch clause.elements {
                case .decls(let members):
                    members.forEach { visit($0.decl, in: scope, into: &result) }
                case .statements(let statements):
                    statements.compactMap { $0.item.as(DeclSyntax.self) }
                        .forEach { visit($0, in: scope, into: &result) }
                default:
                    break
                }
            }
            return
        }
        let isPublic = isEffectivelyPublic(declaration, in: scope)
        if isPublic, needsDocumentation(declaration), !hasDocumentation(declaration) {
            result.append(declaration)
        }
        func visitMembers(of block: MemberBlockSyntax, in scope: Scope) {
            block.members.forEach { visit($0.decl, in: scope, into: &result) }
        }
        if let type = declaration.as(StructDeclSyntax.self) {
            visitMembers(of: type.memberBlock, in: .type(isPublic: isPublic))
        } else if let type = declaration.as(ClassDeclSyntax.self) {
            visitMembers(of: type.memberBlock, in: .type(isPublic: isPublic))
        } else if let type = declaration.as(ActorDeclSyntax.self) {
            visitMembers(of: type.memberBlock, in: .type(isPublic: isPublic))
        } else if let type = declaration.as(EnumDeclSyntax.self) {
            visitMembers(of: type.memberBlock, in: .enumeration(isPublic: isPublic))
        } else if let type = declaration.as(ProtocolDeclSyntax.self) {
            visitMembers(of: type.memberBlock, in: .protocolBody(isPublic: isPublic))
        } else if let type = declaration.as(ExtensionDeclSyntax.self) {
            let access = explicitAccess(of: declaration)
            visitMembers(
                of: type.memberBlock,
                in: .extensionBody(isPublic: access == "public" || access == "open")
            )
        }
    }

    private static func isEffectivelyPublic(_ declaration: DeclSyntax, in scope: Scope) -> Bool {
        let access = explicitAccess(of: declaration)
        let saysPublic = access == "public" || access == "open"
        switch scope {
        case .file:
            return saysPublic
        case .type(let isPublic):
            return isPublic && saysPublic
        case .enumeration(let isPublic):
            return isPublic && (saysPublic || declaration.is(EnumCaseDeclSyntax.self))
        case .protocolBody(let isPublic):
            return isPublic
        case .extensionBody(let isPublic):
            return saysPublic || (access == nil && isPublic)
        }
    }

    private static func explicitAccess(of declaration: DeclSyntax) -> String? {
        let levels: Set<String> = [
            "open", "public", "package", "internal", "fileprivate", "private",
        ]
        return declaration.asProtocol((any WithModifiersSyntax).self)?.modifiers
            .first { $0.detail == nil && levels.contains($0.name.text) }?
            .name.text
    }

    private static func needsDocumentation(_ declaration: DeclSyntax) -> Bool {
        let kinds: [any DeclSyntaxProtocol.Type] = [
            ActorDeclSyntax.self, AssociatedTypeDeclSyntax.self, ClassDeclSyntax.self,
            EnumCaseDeclSyntax.self, EnumDeclSyntax.self, FunctionDeclSyntax.self,
            InitializerDeclSyntax.self, MacroDeclSyntax.self, ProtocolDeclSyntax.self,
            StructDeclSyntax.self, SubscriptDeclSyntax.self, TypeAliasDeclSyntax.self,
            VariableDeclSyntax.self,
        ]
        guard kinds.contains(where: { declaration.is($0) }) else {
            return false
        }
        let modifiers = declaration.asProtocol((any WithModifiersSyntax).self)?.modifiers
        return modifiers?.contains { $0.name.text == "override" } != true
    }

    private static func hasDocumentation(_ declaration: DeclSyntax) -> Bool {
        declaration.leadingTrivia.contains {
            switch $0 {
            case .docLineComment(let text):
                text.dropFirst(3).contains { !$0.isWhitespace }
            case .docBlockComment(let text):
                text.dropFirst(3).dropLast(2).contains { !$0.isWhitespace && $0 != "*" }
            default:
                false
            }
        }
    }
}
