# Agent Notes

Read [README.md](./README.md) and [CONTRIBUTING.md](./CONTRIBUTING.md) before changes.
This is scaffolding only; do not infer media behavior or add dependencies without
an assigned implementation scope.

Keep `main` protected with pull requests, passing CI, and no administrator bypass.
Use task branches from `main`. CI runs formatting, Clippy, tests, and documentation
on Linux with the pinned toolchain; macOS and Windows checks return only when those
platforms become targets. Review the complete diff after checks pass and record
evidence and any remaining limits in the pull request.

Do not publish stable builds before a person installs and uses a representative
candidate and reports on its main workflow. Repeat that check after substantial
UI or workflow changes. Track any required human action in an assigned issue;
automation and agent review do not replace it. Before leaving alpha, obtain an
agreed stable release goal. Release packaging and a documentation site are deferred
until distribution requires them; keep public claims accurate in the meantime.
