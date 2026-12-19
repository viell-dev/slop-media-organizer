# Contributing

The [tag editor](https://github.com/viell-dev/slop-media-organizer/issues/2) is in
alpha, and so is the [library](https://github.com/viell-dev/slop-media-organizer/issues/88).
The current work is [playing
files](https://github.com/viell-dev/slop-media-organizer/issues/91) and a
[playlist](https://github.com/viell-dev/slop-media-organizer/issues/92). Discuss features
outside these areas and major dependencies in an issue before implementing them.

Use a task branch from `main` and submit a pull request. Run every check listed in
[README.md](./README.md#development); CI must pass before merge. Review the whole
diff for correctness, idiomatic Rust, privacy, and agreement with documentation.
The author reviews every change after verification. Request an independent
review when complexity or sensitivity warrants it.

Follow [RELEASING.md](./RELEASING.md) to prepare and publish a prerelease.

Keep `Cargo.lock` tracked. Use the pinned toolchain and stable rustfmt options.
The root package contains the application. The workspace also checks the
modified [Lofty crates](./crates/README.md), which use their upstream lints and
stable formatting settings. Define application lints in `Cargo.toml`. Prefer
narrowly scoped `#[expect(..., reason = "...")]` over blanket lint suppression.
Unsafe code is denied by default and any exception needs a specific safety
justification and review.

Every issue and pull request uses one `Type:` label and at most one `Status:`
label. `Needs: Owner` and `Needs: Human` identify required action and are mutually
exclusive. The catalog is [.github/labels.json](./.github/labels.json).

Agent-authored issues, pull requests, and reviews must prominently disclose the
authoring and submitting agent, model and harness, and the owner's actual review
status. Use an `Assisted-by: <model> via <harness>` commit trailer for agent work.

Contributions are provided under `GPL-3.0-or-later`, unless explicitly stated
otherwise. Keep third-party license notices when incorporating existing work.
