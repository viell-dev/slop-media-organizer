# Publishing a prerelease

Use an x86-64 Linux checkout with the development dependencies in the
[README](./README.md#development), Python 3.11 or newer, and an authenticated GitHub
CLI with permission to push tags. GitHub Actions publishes the assets.

## Prepare the release

1. Choose a bare SemVer version such as `0.1.0-alpha.2`. Set it in `Cargo.toml` and
   run `cargo check --offline` to update the lockfile. Check that the lockfile diff
   only changes the package version. Update the version in the README's status and
   installation sections.
2. Move the **Unreleased** changes in [CHANGELOG.md](./CHANGELOG.md) to a section for
   the version, dated in UTC, and leave an empty **Unreleased** section. The workflow
   copies the dated section's body into the release notes.
3. Decide whether the build has something that only a person can judge: how it looks
   and feels, or which of several ways to go. Without that, it needs no test request.
   Otherwise open and assign one before publication. Link it from the changelog section,
   release tracker and preparation PR. State which stable release it blocks. Ask only
   what needs a person, not for what a test or an agent can check, and let no other work
   wait for the answer. Explain each thing that the request asks about for someone who
   does not know that it exists: what it is for, where to find it and how to use it.
   Show it in a clear screenshot with made-up songs in GTK's default light theme.
   `gh issue edit <number> --attach '<file>#<description>'` uploads one, with the
   description as its alternative text. Report the checks already run, including real
   input for gestures and shortcuts. Group the questions at the end and say which
   picture each is about. Let the tester use their own files and setup.
4. Open a release preparation PR. Run formatting, Clippy, tests, Rustdoc and the GTK
   smoke test from the README and wait for PR CI. On Ubuntu 24.04, run
   `packaging/package-linux.sh` with an output directory, check the checksum,
   extract into a temporary directory, and start the packaged binary. Record the
   tested commit, commands, results, review and remaining limits in the PR. After
   merging, repeat applicable checks on the exact candidate if the PR evidence no
   longer applies. Wait for successful **CI** from a push to `main` for the exact
   commit to be tagged. A PR's CI or another commit's CI cannot qualify the
   candidate.

Before the first stable release, agree on the stable release goal and record a human
report from installing and using a representative candidate for the main workflow.
Repeat focused human testing after substantial UI or workflow changes. Record the
report separately from the disposition, resolve release blockers, and record any
changes from the tested candidate in the release PR.

## Tag and publish

From the repository root, fetch `main`, then confirm the selected commit and its
successful push CI before tagging it. Use the reviewed candidate SHA in place of
`origin/main` if main has advanced and verify that it remains an ancestor.

```sh
git fetch origin
commit=$(git rev-parse origin/main)
gh run list --workflow ci.yml --branch main --event push --commit "$commit" \
  --limit 1 --json headSha,status,conclusion,url
```

Check that the result names that SHA, with status `completed` and conclusion
`success`. Check the package version and dated changelog in that commit. Then create
and push only the release tag.

```sh
version=0.1.0-alpha.2
git tag -a "$version" "$commit" -m "Release $version"
git push origin "refs/tags/$version"
```

Check the **Release** workflow in GitHub Actions. It verifies the tag, notes, main
ancestry and push CI, then builds on Ubuntu 24.04 in a job without write
permissions. A separate job attests the tarball and uploads both assets to a draft
before publishing. Versions with a prerelease component publish as GitHub
prereleases.

## Verify the published build

In an empty download directory, set the release version and run these commands.

```sh
version=0.1.0-alpha.2
repo=viell-dev/slop-media-organizer
archive="slop-media-organizer-$version-x86_64-linux.tar.gz"
gh release download "$version" -R "$repo" -p "$archive" -p "$archive.sha256"
sha256sum --check "$archive.sha256"
gh attestation verify "$archive" -R "$repo" \
  --signer-workflow "$repo/.github/workflows/release.yml" \
  --source-ref "refs/tags/$version" --source-digest "$commit"
prefix=$(mktemp -d)
tar -xzf "$archive" -C "$prefix"
"$prefix/bin/slop-media-organizer" --help
"$prefix/bin/slop-media-organizer"
```

Set `commit` to the verified release commit SHA if using a new shell. Run the last
command on a GTK desktop or suitable virtual display, confirm the window opens, and
close it. Check the release's version, notes and prerelease flag. Record the results in
the release PR. If the build has a test request, add direct links to the verified assets
and the README installation instructions to it before handoff.

## Recover from failure

Inspect the workflow log and the Releases page, including drafts. If a run failed,
abandon that version and prepare the next prerelease number through a new PR and a
new tag. Keep the existing tag at its original commit and keep all published bytes
intact. An incomplete draft can remain unpublished for diagnosis. Reruns refuse an
existing release or draft for that version. If a run reports failure after
publishing, verify the release and record the outcome before directing testers to
any build.
