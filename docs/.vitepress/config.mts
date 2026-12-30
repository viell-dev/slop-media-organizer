// The documentation site, built with VitePress and served by GitHub Pages, as versions.md
// describes. The version that a build describes is the one in Cargo.toml. The Pages workflow
// builds the tag of a release and names it in DOCS_RELEASE, with its commit in DOCS_COMMIT. A build
// without them, as on a pull request or a developer's machine, says that it describes the
// development version.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitepress";

const repository = "https://github.com/viell-dev/slop-media-organizer";
/** The path of the site on GitHub Pages, where the guide to the latest release is. */
const siteRoot = "/slop-media-organizer/";
const siteUrl = `https://viell-dev.github.io${siteRoot}`;

/** The version of the app in this checkout. */
function appVersion(): string {
  const manifest = fileURLToPath(new URL("../../Cargo.toml", import.meta.url));
  const found = /^version = "([^"]+)"$/m.exec(readFileSync(manifest, "utf8"));
  if (found?.[1] === undefined) throw new Error(`${manifest} names no version`);
  return found[1];
}

function gitCommit(): string {
  try {
    return execFileSync("git", ["rev-parse", "HEAD"], {
      encoding: "utf8",
    }).trim();
  } catch {
    return "unknown";
  }
}

const version = appVersion();
const release = process.env.DOCS_RELEASE;
if (release !== undefined && release !== version) {
  throw new Error(`DOCS_RELEASE is ${release}, but Cargo.toml has ${version}`);
}
const released = release !== undefined;
const commit = process.env.DOCS_COMMIT ?? gitCommit();
const state = released
  ? `Describes Media Organizer ${version}`
  : "Describes the development version";
/** What GitHub has for the latest stable release, and for this version in place of it. */
const latest = `${repository}/releases/latest`;
const latestFiles = `${latest}/download/`;
const ownRelease = `${repository}/releases/tag/${version}`;
const ownFiles = `${repository}/releases/download/${version}/`;

export default defineConfig({
  title: "Media Organizer",
  description:
    "Media Organizer organizes, tags and plays your music and the video around it, on Linux and Windows.",
  lang: "en-US",
  base: siteRoot,
  cleanUrls: true,
  lastUpdated: false,
  sitemap: { hostname: siteUrl },
  head: [
    ["link", { rel: "icon", type: "image/svg+xml", href: `${siteRoot}icon.svg` }],
    ["meta", { name: "media-organizer-docs-commit", content: commit }],
  ],
  // A page names the version that it describes as {{ $frontmatter.version }}.
  transformPageData(page) {
    page.frontmatter.version = version;
  },
  markdown: {
    // A link to the latest stable release, or to a file of it under releases/latest/download/,
    // leads to the version that this guide describes. So each guide offers its own version, also
    // a test build, which GitHub never counts as the latest, or an earlier one.
    config(md) {
      md.core.ruler.push("media_organizer_downloads", (state) => {
        for (const token of state.tokens) {
          for (const child of token.children ?? []) {
            if (child.type !== "link_open") continue;
            const href = child.attrGet("href");
            if (href === latest) {
              child.attrSet("href", ownRelease);
            } else if (href?.startsWith(latestFiles) === true) {
              child.attrSet("href", ownFiles + href.slice(latestFiles.length));
            }
          }
        }
      });
    },
  },
  // What the check of a deployment reads back: the commit that the site was built from, the
  // version that it describes, and its pages by their addresses.
  async buildEnd({ outDir, pages }) {
    const record = {
      commit,
      version,
      released,
      pages: pages
        .map((page) =>
          page.replace(/(^|\/)index\.md$/, "$1").replace(/\.md$/, ""),
        )
        .sort(),
    };
    await writeFile(
      join(outDir, "version.json"),
      `${JSON.stringify(record, null, 2)}\n`,
    );
  },
  themeConfig: {
    logo: { src: "/icon.svg", alt: "" },
    nav: [
      { text: "Guide", link: "/what-it-is" },
      { text: "Download", link: "/install" },
      {
        text: released ? version : "Development",
        items: [
          {
            text: "What is new",
            link: `${repository}/blob/main/CHANGELOG.md`,
          },
          { text: "All releases", link: `${repository}/releases` },
          { text: "Versions of this site", link: "/versions" },
        ],
      },
    ],
    sidebar: [
      {
        text: "Getting started",
        items: [
          { text: "What Media Organizer is", link: "/what-it-is" },
          { text: "Install it on Windows or Linux", link: "/install" },
          { text: "Quick guide", link: "/quick-guide" },
        ],
      },
      {
        text: "Finding and playing",
        items: [
          { text: "The library and its folders", link: "/library" },
          { text: "Browsing and searching", link: "/browsing" },
          { text: "Columns, presets and panels", link: "/columns" },
          { text: "Playing music and the playlist", link: "/playing" },
          { text: "Sound", link: "/sound" },
          { text: "Videos and discs", link: "/videos" },
          { text: "Favorites and ratings", link: "/favorites" },
        ],
      },
      {
        text: "Putting your collection in order",
        items: [
          { text: "Edit tags in the table", link: "/edit-tags" },
          { text: "Save your edits", link: "/saving" },
          { text: "Edit tags one file at a time", link: "/wizard" },
          { text: "Tags from file names", link: "/file-names" },
          { text: "Look up tags", link: "/lookup" },
          { text: "Pictures, lyrics and credits", link: "/pictures" },
          { text: "Rename and sort files", link: "/renaming" },
          { text: "Convert files", link: "/converting" },
          { text: "Rip a CD", link: "/ripping" },
          { text: "Recordings with several songs", link: "/subtracks" },
          { text: "Problems with files, and deleting", link: "/problems" },
        ],
      },
      {
        text: "Control over your files",
        items: [
          { text: "What a save changes in a file", link: "/metadata" },
          { text: "Where tags are stored", link: "/tag-mapping" },
          { text: "Tags of your own", link: "/custom-tags" },
          { text: "Several values and artists", link: "/several-values" },
          { text: "Dates", link: "/dates" },
          { text: "What only the library knows", link: "/library-only" },
        ],
      },
      {
        text: "Reference",
        items: [
          { text: "Settings", link: "/settings" },
          { text: "Keyboard and accessibility", link: "/keyboard" },
          { text: "Supported formats", link: "/formats" },
          { text: "Fields of each tag", link: "/tag-fields" },
          { text: "Folders and files of the app", link: "/app-files" },
          { text: "Other packages and older versions", link: "/packages" },
          { text: "What discs need", link: "/discs" },
          { text: "Known limits", link: "/limits" },
          { text: "Problems and reports", link: "/reporting" },
          { text: "Versions of this site", link: "/versions" },
        ],
      },
      {
        text: "For developers",
        items: [
          { text: "How the app is built", link: "/architecture" },
          { text: "Building and checking", link: "/building" },
          { text: "Translating the app", link: "/translating" },
        ],
      },
    ],
    search: { provider: "local" },
    outline: { level: [2, 3] },
    socialLinks: [{ icon: "github", link: repository }],
    editLink: {
      pattern: `${repository}/edit/main/docs/:path`,
      text: "Edit this page on GitHub",
    },
    footer: {
      message: `${state}, built from <a href="${repository}/commit/${commit}">${commit.slice(0, 7)}</a> · <a href="${repository}/blob/main/LICENSE">GPL-3.0-or-later</a> · Written and maintained by AI agents`,
    },
  },
});
