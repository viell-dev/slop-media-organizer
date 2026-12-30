# Agent Notes

Read [README.md](./README.md) and [CONTRIBUTING.md](./CONTRIBUTING.md) before changes. Keep
changes within the assigned issue.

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

The documentation site is in [`docs/`](./docs), and
[CONTRIBUTING.md](./CONTRIBUTING.md#the-documentation-site) says how to build it and how its
pictures are taken. It is published from the tag of the newest release, so its pages describe
that release, while [README.md](./README.md) describes `main`. Where a change alters what a page
says, change the page in the same pull request, and keep public claims accurate on both.
