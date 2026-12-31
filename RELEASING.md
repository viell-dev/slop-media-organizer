# Publishing a prerelease

Use an x86-64 Linux checkout with what [Building and checking](./docs/building.md) names, Python
3.11 or newer, and an authenticated GitHub CLI with permission to push tags. GitHub Actions
publishes the assets for Linux and Windows.

## Prepare the release

1. Choose a bare SemVer version such as `0.1.0-alpha.2`. Set it in `Cargo.toml` and run
   `cargo check --offline` to update the lockfile. Check that the lockfile diff only changes the
   package version. Update the version in the README: its section **Download** names it, and has it
   in the links to the installer and the AppImage. For the first release with Linux packages,
   replace the preview in the README with links to both files and to the published guide. Use a
   numbered `alpha`, `beta` or `rc` for a prerelease, such as `0.1.0-rc.1`. The `.deb` and `.rpm`
   use a tilde before it, as in `0.1.0~rc.1-1`, so the final `0.1.0-1` replaces it.
   The version also decides about the languages that nobody has signed off in
   `po/languages`. The betas of `0.1.0` offer them, and every other version leaves them
   out, from the first release candidate on. If a language goes that way, the changelog
   has to say so: whoever has chosen it gets the app in English again.
2. Move the **Unreleased** changes in [CHANGELOG.md](./CHANGELOG.md) to a section for the version,
   dated in UTC, and leave an empty **Unreleased** section. The workflow copies the dated section's
   body into the release notes, after a line with links to the installer, AppImage, `.deb` and
   `.rpm`. It joins the lines of each paragraph, as GitHub would show every line break. Where the
   notes send a reader to instructions, link to the page of the
   [guide](https://viell-dev.github.io/slop-media-organizer/) that has them. The site shows that
   page as this release has it once the release is published. Check that the pages in `docs/`
   describe what the release changes.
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
4. For a beta, a release candidate or a stable version, [try to break the
   app](#try-to-break-the-app).
5. Open a release preparation PR. Run [the checks](./docs/building.md#the-checks) and [the test of
   the window](./docs/building.md#the-test-of-the-window), and wait for PR CI, which also makes the
   Windows package and the installer and tries both. On Ubuntu 24.04, run
   `packaging/package-linux.sh` with an output directory, check the checksum, extract into a
   temporary directory, and start the packaged binary. Run `packaging/package-appimage.sh` with an
   output directory where Docker is available, start the AppImage, and use it to update from the
   previous release. Check the [packages for Debian, Ubuntu and
   Fedora](#packages-for-debian-ubuntu-and-fedora) in CI. Record the tested commit, commands,
   results, review and remaining limits in the PR. After merging, repeat applicable checks on the
   exact candidate if the PR evidence no longer applies. Wait for successful **CI** from a push to
   `main` for the exact commit to be tagged. A PR's CI or another commit's CI cannot qualify the
   candidate.

The goal for the first stable release, `0.1.0`, is agreed on in
[#589](https://github.com/viell-dev/slop-media-organizer/issues/589): what it contains, and
when the test builds become betas and release candidates. Before that release, record a human
report from installing and using a representative candidate for the main workflow.
Repeat focused human testing after substantial UI or workflow changes. Record the
report separately from the disposition, resolve release blockers, and record any
changes from the tested candidate in the release PR.

## Try to break the app

No version may lose a user's files, tags or library. Every version that is published, alphas too,
needs all checks to pass, and a file that once broke the app is in them as a test. Before a beta, a
release candidate or a stable version, also do these two things:

1. Try [damaged files](./docs/building.md#damaged-files) for an hour, which can run beside the second
   one. The version is the seed, so each release tries other files:

   ```sh
   cargo run --release --locked --example damaged_files -- 60
   ```

2. Spend about an hour on what has changed since the last version that had this. Look for a way to
   lose data or to end the app with it, in copies of files and with a library that nobody needs. Use
   real interruptions where they fit the change: the app is killed during a save, a drive or a
   network folder goes away, a drive is full, a file or a folder cannot be written, or two copies of
   the app run at once.

Write into the release preparation PR what you tried and what came of it, with the seed and the
number of files. The release has to wait if one of these happened:

- A file or its tags are lost or damaged.
- The library or the settings are lost.
- The app does not start, or it crashes in normal use.

Everything else that is worth a fix gets an issue. Ask first whether a user can get there at all, and
whether the fix is worth its upkeep. Both rounds have a fixed length, and finding something is no
reason to repeat them: the fix gets a test, and you try again only what it touches.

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

Check the **Release** workflow in GitHub Actions. It verifies the tag, notes, main ancestry and push
CI, then builds the tarball on Ubuntu 24.04, the AppImage in a container, the `.deb` and `.rpm` from
that AppImage, and the package and installer for Windows on Windows, in jobs without write
permissions. Another computer with Windows starts the package, and installs, updates and removes the
app with the installer. A separate job attests the files and uploads them to a draft before
publishing. Versions with a prerelease component publish as GitHub prereleases.

The last job starts the **Pages** workflow, which publishes the guide in `docs/` as the tag has it,
and then reads the published site back. That is a run of its own. The release is complete before it
starts, and stays as it is if the guide cannot be published.

Apps that are in use rely on what every release so far has had, so keep these as they are:

- The tag is the bare version. The files are called `Media_Organizer-x86_64.AppImage` and
  `Media_Organizer-x86_64-setup.exe`, and GitHub states their sizes and SHA-256 digests.
- `--version` prints the name of the program, a space and the version, without a display. An update
  starts the new AppImage with it, and only installs it if that is the version of the release.
  `0.1.0-alpha.25` and `0.1.0-alpha.26` compare the name as well, so `AppRun` gives them the one
  that they have, `slop-media-organizer`.
- A stable version only looks at GitHub's latest release, unless the user wants test versions as
  well. So a prerelease has to have that flag.
- The part of the version after the hyphen starts with `alpha.`, `beta.` or `rc.`. It decides [who
  gets the version](./docs/packages.md#which-version-an-update-gets): the app takes any other word
  for an alpha.

If a later version cannot be installed that way, leave the file with its name out. The app then
offers the newest release that has it, and otherwise says where to download the new version. It
shows the notes of all versions in between, as far as they are among the newest 100 releases.

Do not replace a published file. If a release turns out to be bad, publish a newer one: an
AppImage never goes back by itself.

These are the assets, each with a `.sha256` file:

- `Media_Organizer-VERSION-x86_64-linux.tar.gz`: the app for Linux.
- `Media_Organizer-x86_64.AppImage`: the app for Linux with [its
  libraries](#what-is-in-the-appimage).
- `Media_Organizer-x86_64.deb` and `Media_Organizer-x86_64.rpm` for Linux, with the same libraries
  and corresponding sources as the AppImage.
- `Media_Organizer-x86_64-setup.exe`: the installer for Windows.
- `Media_Organizer-VERSION-x86_64-windows.zip`: the same files for Windows, [with all
  libraries](#the-windows-package).
- `Media_Organizer-VERSION-appimage-sources.tar` and
  `Media_Organizer-VERSION-x86_64-windows-sources.zip`: the sources of those libraries. They have to
  stay for as long as the packages do.

## Verify the published build

In an empty download directory, set the release version and run these commands.

```sh
version=0.1.0-alpha.2
repo=viell-dev/slop-media-organizer
archive="Media_Organizer-$version-x86_64-linux.tar.gz"
gh release download "$version" -R "$repo" -p "$archive" -p "$archive.sha256"
sha256sum --check "$archive.sha256"
gh attestation verify "$archive" -R "$repo" \
  --signer-workflow "$repo/.github/workflows/release.yml" \
  --source-ref "refs/tags/$version" --source-digest "$commit"
prefix=$(mktemp -d)
tar -xzf "$archive" -C "$prefix"
"$prefix/bin/media-organizer" --help
"$prefix/bin/media-organizer"
```

Set `commit` to the verified release commit SHA if using a new shell. Run the last
command on a GTK desktop or suitable virtual display, confirm the window opens, and
close it. Check the release's version, notes and prerelease flag. Record the results in
the release PR. If the build has a test request, add direct links to the verified assets and to
the page that says [how to install
it](https://viell-dev.github.io/slop-media-organizer/install) before handoff.

Check that the guide was published. The newest run of the **Pages** workflow has to have ended
with `success`, and the line at the bottom of the
[site](https://viell-dev.github.io/slop-media-organizer/) has to name the version and the commit of
the release.

```sh
gh run list --workflow pages.yml --limit 1 --json status,conclusion,url
```

Check the AppImage in the same way as the tarball, and update an AppImage of the previous release
with its **Update** button. The new version has to start after **Restart Now**, and show its
version under **Updates** in **Settings**.

```sh
file=Media_Organizer-x86_64.AppImage
gh release download "$version" -R "$repo" -p "$file" -p "$file.sha256"
sha256sum --check "$file.sha256"
gh attestation verify "$file" -R "$repo" \
  --signer-workflow "$repo/.github/workflows/release.yml" \
  --source-ref "refs/tags/$version" --source-digest "$commit"
chmod +x "$file" && "./$file" --version
```

## Packages for Debian, Ubuntu and Fedora

After `packaging/package-appimage.sh`, on Ubuntu 24.04 with Docker, `rpm` and `desktop-file-utils`
installed, build both installers and test them. Use a separate directory for the older packages.
Only the files in `dist` go into the release.

```sh
packaging/package-installers.sh dist older
(cd dist && sha256sum --check -- *.sha256)
packaging/appimage/try-all.sh dist/Media_Organizer-x86_64.AppImage older
```

The [guide](./docs/packages.md#debian-ubuntu-and-fedora) has the commands to install, update and
remove the packages. Keep its list of systems in step with `try-all.sh`. On each one a fresh
container installs the older build, starts it, installs the new file with `apt` or `dnf`, checks the
menu entry, plays a song, converts files and removes the package. The library, playlist, settings
and any menu entry of the user must stay. The release workflow takes the first release on the list
with packages that both package managers consider older. If there is none, and in CI, the script
builds them from the published AppImage of `0.1.0-beta.2` with package revision 0.

The app only announces an update. There is no package repository. Publish both files on GitHub with
the AppImage and its sources, checksums and attestations. The libraries belong to the app alone.
When the [list of system libraries](./packaging/appimage/libraries.toml) changes, check the
dependencies in `packaging/package-installers.sh` too.

## What is in the AppImage

[`packaging/appimage`](./packaging/appimage) has everything for it:

- The `Dockerfile` has the steps, which run in Debian 13. Debian maintains GTK and the other
  libraries there with security fixes, and they are recent enough for the app and old enough for
  other distributions. The date in the image's digest does not matter for these fixes, as the
  build installs the current packages.
- `build-media.sh` builds FFmpeg, libplacebo and mpv's library from Debian's sources with only what
  the app uses. Debian's own packages need more than 200 libraries, one of which has a license that
  does not fit the app's. FFmpeg's program, with which the app converts songs, goes beside the app.
  It reads what the app plays, but writes only the formats that are named there, so add those that
  the app gets. The script also gets the two files with which libbluray runs menus that are Java
  programs, from Debian's package `libbluray-bdj`. They go beside libbluray, and only work with the
  version that they are from.
- `build-gtk.sh` does the same for GTK, with the changes in `patches`. Each of them says why it is
  there. Remove one when Debian's GTK has it.
- `libraries.toml` names the libraries that go into the AppImage, and those that have to come
  from the system, such as the graphics drivers and what belongs to them. `bundle.py` stops
  the build if the app needs a library that is in neither list, so decide on each new one: it
  can stay out only if every desktop has it, in a version that is new enough. It also collects
  the license texts, and the names of the source packages.
- `AppRun` starts the app with the modules and settings of GTK that are inside, and with the modules
  that ask the gvfs of the system for drives.
- `pack.sh` puts it all together with the
  [runtime](https://github.com/AppImage/type2-runtime) that mounts it. It also puts the source
  code of the libraries into `Media_Organizer-VERSION-appimage-sources.tar`, with these
  scripts. The licenses of FFmpeg, mpv, GTK and others ask for that, so publish it with every
  AppImage. `licenses` has the notices of what is in the runtime and not in Debian.
- `try-all.sh` starts the AppImage on several distributions, each in a new container without FFmpeg,
  and converts songs with the one inside.

A security fix in one of the libraries only reaches users with a new release. Check Debian's
[security announcements](https://www.debian.org/security/) for FFmpeg and GTK during maintenance.
Disc menus need a newer [mpv](https://tracker.debian.org/pkg/mpv) and
[libplacebo](https://tracker.debian.org/pkg/libplacebo) than Debian 13 has. Check both of these
separately. Their sources come from a snapshot of Debian testing, so a rebuild alone misses fixes.
Update the snapshot date and the package versions together in `build-media.sh`. Publish a build when
a fix affects playing or reading a file.

`gh attestation verify` takes the names of the package and the installer for Windows in the same
way, and [Check a download](./docs/packages.md#check-a-download) has the command that checks them
on Windows. Install the app on a computer without development tools, as it is to find all libraries
in its own folder. If the previous release can update itself, install that one first, and use its
**Update** button. The app has to open again after **Restart Now**, and show the new version under
**Updates** in **Settings**.

## The Windows package

`packaging/package_windows.py` makes it on Windows. Besides what [the build on
Windows](./docs/building.md#on-windows) needs, it needs the MSYS2 packages in
`.github/actions/windows/action.yml`:

```powershell
python packaging/package_windows.py OUTPUT_DIRECTORY
```

With the path of a program after the directory, it packages that one instead of building a release,
and leaves the sources out.

- **Libraries** come from the installed version of MSYS2, which the workflow updates first. The
  script follows what the program needs, and stops if a library is neither there nor part of
  Windows.
- **FFmpeg's program** goes beside the app, which converts songs with it. It is the one of MSYS2, as
  the libraries that it needs are there for the player already. `packaging/start_windows_app.ps1`
  tries it.
- **License texts** are in the package. A few packages of MSYS2 have none. The script stops at
  each new one: add the text to `packaging/licenses` and the library to `LEFT_OUT`.
- **Sources** of all libraries whose license can ask for them go into an archive of their own.
  MSYS2 deletes old ones in less than two years, so a link to them would not be enough. A license
  that needs no source belongs in `PERMISSIVE`.
- **libdvdcss** is left out, as it breaks the copy protection of DVDs, which some countries forbid
  to distribute. The script builds libdvdread without it.
- **Menus of Blu-ray discs** can be Java programs. libbluray runs them with two files, which MSYS2
  does not have, so the script builds them from the same sources. Besides the packages above, that
  needs a Java Development Kit and [Apache Ant](https://ant.apache.org/) on the `PATH`, which
  GitHub's Windows images have. The package has no Java itself.

### The installer

The script also makes the installer, with [Inno Setup](https://jrsoftware.org/isinfo.php) and
`packaging/windows_setup.iss`. The compiler, `iscc`, has to be on the `PATH`. The workflow gets it
as a portable copy, whose version and SHA-256 are in `.github/actions/windows/action.yml`. Look for
a newer version during maintenance.

Installations rely on what every release so far has had, so keep these as they are:

- `AppId`. A new installer finds the installed version by it.
- The file `installed-files.txt` in the installed folder. An update deletes the files in this list
  that the new version no longer has.
- The name `Media_Organizer-x86_64-setup.exe`. Links to the newest one use it, and so do the updates
  of the app.
- `/SILENT`, `/DIR` and `/OPEN`, with which the app starts the installer of a newer version. The last
  one is of `windows_setup.iss`. It names the app, which the installer opens at the end, also if it
  has installed nothing.

The installer closes the app by closing its window, and not through Windows, which GTK obeys by
ending the app in the middle of a save. So keep `CloseApplications=no`.

The setup is in the language of Windows, if that one is signed off in `po/languages`. It gets a
language in `windows_setup.iss`, together with the texts of its own there. To try one out before the
sign-off, make the setup with `ALLOW_UNCHECKED_LANGUAGES=1` and start it with `/LANG=sv`.

`packaging/try_windows_setup.ps1` installs, updates and removes the app without questions, for the
user who runs it. It refuses to start if the app is installed already. It does not see the pages and
questions of the installer, so click through them after changing the script.

## Recover from failure

Inspect the workflow log and the Releases page, including drafts. If a job failed before there is a
draft or a release, and the reason was not in the commit, such as a download that did not work,
rerun the failed jobs. Otherwise, abandon that version and prepare the next prerelease number
through a new PR and a new tag. Keep the existing tag at its original commit and keep all published
bytes intact. An incomplete draft can remain unpublished for diagnosis. Reruns refuse an existing
release or draft for that version. If a run reports failure after publishing, verify the release and
record the outcome before directing testers to any build.

If only the guide failed, in the last job of the release or in the **Pages** run that it started,
the release is complete and the site still shows the guide of the release before. Read the log of
the **Pages** run. It fails if a page cannot be built, if a link leads nowhere, or if the published
site is not the one that was built. Another site that is down for a while can be the reason too.
Then start it again:

```sh
gh workflow run pages.yml --ref main
```

If a page of the release itself is the reason, correct it on `main` through a pull request, and
publish that commit of `main` in place of the tag with `-f commit=<SHA>`. `Cargo.toml` still has to
have the version of the release there.
