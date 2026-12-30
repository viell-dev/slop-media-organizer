# Agent Notes

Read [CONTRIBUTING.md](./CONTRIBUTING.md) before changes, and [How the app is
built](./docs/architecture.md) before your first change to the code. Keep changes within the
assigned issue.

Keep `main` protected with pull requests, passing CI, and no administrator bypass.
Use task branches from `main`. CI runs Clippy and tests on Linux and Windows, and formatting
and documentation on Linux, with the pinned toolchain. macOS checks return only when that
platform becomes a target. Review the complete diff after checks pass and record
evidence and any remaining limits in the pull request.

Before requesting a human test, verify observable behavior yourself and record the results and
limits in the issue. Test grid logic in Rust and exercise actual key and pointer input for
shortcuts, focus and hit targets. Calling a command directly misses those paths. Keep untested
mechanics with the agent and explain any specific environment gap. Ask people only what needs a
person: how something looks and feels, whether they could tell what a command would do, and which of
several ways they want. Never ask them to try what a test or an agent can check, even when it is new.

Do not publish stable builds before a person installs and uses a representative
candidate and reports on its main workflow. Repeat that check after substantial
UI or workflow changes. Track any required human action in an assigned issue;
automation and agent review do not replace it. Before leaving alpha, obtain an
agreed stable release goal. Publish prereleases by following
[RELEASING.md](./RELEASING.md).

Each document has its subject, and says it once:

- [README.md](./README.md) is about the project and the repository: what the app is in a few
  lines, the downloads, the state of the project, and where everything else is. It does not explain
  how to use the app. The packages have a copy of it.
- The guide in [`docs/`](./docs) explains the app to its users, and has the pages for developers and
  translators. [CONTRIBUTING.md](./CONTRIBUTING.md#the-documentation-site) says how to build it and
  how its pictures are taken. The website shows it as the tag of the newest release has it, and each
  release publishes it again. So the page on the branch and **Unreleased** in
  [CHANGELOG.md](./CHANGELOG.md) describe a change that is not released yet.
- [CONTRIBUTING.md](./CONTRIBUTING.md) has the rules for a contribution, and
  [RELEASING.md](./RELEASING.md) how a build is published.

Where a change alters what a page says, change the page in the same pull request, and add what
changes for a user to the changelog. Keep public claims the same in all of these, in the texts of
the app, and in what the packages say about it.
