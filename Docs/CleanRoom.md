# Clean room and privacy

## The code is ours

rork-markdown is written from scratch. Its source, tests, fixtures and documentation are original work, licensed under the Apache License 2.0.

You may study other projects to learn how Markdown should behave, which cases break renderers and how fast a renderer can be. That includes enriched-markdown and its fork at rorkai/enriched-markdown-ios, both under the MIT license, as well as Apple's frameworks and their documentation, swift-markdown, the CommonMark and GitHub Flavored Markdown specifications, and other open-source renderers. Running another renderer on the same input and comparing the result is the main way to check behaviour, and the parity harness does exactly that.

You may not copy, port or translate another project's source into this repository, in whole or in pieces, except through the dedicated pull request described below. Renaming identifiers or reordering lines does not make copied code original. The same holds for comments, documentation and test fixtures. When you learned a behaviour from another project, write the code from the behaviour, and say in the pull request where the behaviour came from.

A dependency is used through its public API, never copied. [Engineering.md](Engineering.md#dependencies) says which dependencies are allowed.

## Adapting code under its licence

The only exception to writing from scratch is a dedicated pull request that a maintainer approves before the work starts. It adapts the code under its licence and holds nothing else. Its description says what was adapted and why writing it from scratch was worse. Source files carry no licence headers, so the project's copyright and licence notice go into a `NOTICE` file at the repository root, with the project's name, link and version and the files that hold the adapted code. The repository has no `NOTICE` file yet because nothing has been adapted.

Data has licences too. The CommonMark specification and its examples are under CC BY-SA 4.0 (2026-12-09). Examples copied into the repository keep that licence and need a `NOTICE` entry, so prefer reading them from a pinned copy outside the repository.

## Nothing private

The repository is public, and so is everything attached to it. Code, documentation, fixtures, the demo app, commit messages, pull requests, issues and review replies never contain any of these.

- The names or descriptions of the maintainers' internal products, services, infrastructure or tools.
- The names of people, customers or companies who reported or ran into a problem.
- Private conversations, tickets, dashboards or analytics, or links to them.
- User data of any kind, including chat transcripts, model replies and documents, even with names removed.
- Local paths, machine names, credentials or tokens.

The company that maintains the library appears only as part of the package name.

Describe a bug through the library. Give the input that triggers it, the iOS version, the device, the text size and the script, and leave out the app where it showed up. "A table cell with Arabic text clips its last line at the largest accessibility text size" is a complete bug report.

Fixtures and demo content are neutral. Write them yourself, or use text that is in the public domain or under a licence recorded in `NOTICE`. When a bug came from a real document, write a synthetic document with the same structure, length and scripts. Keep samples free of politics, religion, brands and anything a reader could take as a statement by the maintainers.

`check-text public` rejects the company name outside the package name, links into private workspaces such as a Slack workspace or a Notion page, home directory paths and references to private agent conversations. It reads every tracked file and its path, and the title, description and commits of every pull request, bots included. For each commit it reads every file the commit adds or changes, as the commit left it, because a detail that a later commit removes is still published. A file it cannot read as UTF-8 text fails, unless its extension marks a binary asset such as an image or a font. Links to public documentation of the same services pass. Reviewers check the rest.
