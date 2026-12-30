// Check the links and pictures of the built site in .vitepress/dist:
//
//   node check-links.mjs                        those within the site, and to files of the repository
//   node check-links.mjs --external             also those to other sites
//   node check-links.mjs --external --downloads also those to a release and its files
//
// A link within the site has to lead to a page, and with a `#` to a place on it. A link to a file
// of the repository on `main`, as the links to edit a page are, has to name a file of this
// checkout, as the file can be new in the same pull request. A release and its files are only
// there once it is published, so only the Pages workflow asks for them.

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, posix, relative } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const dist = join(here, ".vitepress", "dist");
const checkout = join(here, "..");
const repository = "https://github.com/viell-dev/slop-media-organizer";
const base = "/slop-media-organizer/";
const external = process.argv.includes("--external");
const downloads = process.argv.includes("--downloads");

/** Every file below `folder`, by its path from there. */
function files(folder, prefix = "") {
  return readdirSync(join(folder, prefix), { withFileTypes: true }).flatMap(
    (entry) =>
      entry.isDirectory()
        ? files(folder, posix.join(prefix, entry.name))
        : [posix.join(prefix, entry.name)],
  );
}

function decode(text) {
  return text
    .replaceAll("&amp;", "&")
    .replaceAll("&quot;", '"')
    .replaceAll("&#39;", "'")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">");
}

if (!existsSync(dist)) {
  console.error("Build the site first: npm run build");
  process.exit(1);
}
const built = new Set(files(dist));
const pages = [...built].filter((file) => file.endsWith(".html"));
const html = new Map(
  pages.map((page) => [page, readFileSync(join(dist, page), "utf8")]),
);

/** The file of the site that an address below its root is served from, if there is one. */
function served(path) {
  const candidates = [path, `${path}.html`, posix.join(path, "index.html")];
  return candidates.find((candidate) => built.has(candidate));
}

/** Whether `page` has a place called `fragment`. */
function hasPlace(page, fragment) {
  const text = html.get(page);
  if (text === undefined) return true;
  const id = decodeURIComponent(fragment);
  return text.includes(`id="${id}"`) || text.includes(`name="${id}"`);
}

const problems = [];
/** Addresses outside the site, with the pages that link to them. */
const outside = new Map();

for (const [page, text] of html) {
  for (const [, , raw] of text.matchAll(/\s(href|src)="([^"]*)"/g)) {
    const link = decode(raw);
    if (/^(mailto:|data:|javascript:)/.test(link) || link === "") continue;
    if (/^https?:\/\//.test(link)) {
      outside.set(link, [...(outside.get(link) ?? []), page]);
      continue;
    }
    const [address, fragment] = link.split("#", 2);
    let target = page;
    if (address !== "") {
      const absolute = address.startsWith("/")
        ? address
        : posix.join(base, dirname(page), address);
      if (!absolute.startsWith(base) && `${absolute}/` !== base) {
        problems.push(`${page}: ${link} leaves the site's folder ${base}`);
        continue;
      }
      target = served(posix.normalize(absolute).slice(base.length));
      if (target === undefined) {
        problems.push(`${page}: ${link} leads nowhere`);
        continue;
      }
    }
    if (fragment !== undefined && fragment !== "" && !hasPlace(target, fragment)) {
      problems.push(`${page}: ${link} names a place that ${target} does not have`);
    }
  }
}

/**
 * Ask for `address` up to three times. Returns what is wrong with it, if anything. A site that is
 * down for the moment or slow says nothing about the link, so that is only a warning.
 */
async function answer(address) {
  let last = "";
  for (let attempt = 0; attempt < 3; attempt++) {
    if (attempt > 0) await sleep(5000 * attempt);
    try {
      const response = await fetch(address, {
        headers: { "user-agent": "media-organizer-docs-link-check" },
        signal: AbortSignal.timeout(30_000),
      });
      await response.body?.cancel();
      if (response.ok) return undefined;
      last = `answers ${response.status}`;
      // The site is there but does not answer programs, or not this often.
      if ([401, 403, 429].includes(response.status)) break;
      if (response.status < 500) return last;
    } catch (error) {
      if (error?.cause?.code === "ENOTFOUND") return "names a site that does not exist";
      last = `does not answer (${error instanceof Error ? error.message : error})`;
    }
  }
  console.warn(`Could not check ${address}: it ${last}`);
  return undefined;
}

let asked = 0;
for (const [address, from] of outside) {
  const where = [...new Set(from)].join(", ");
  if (address.startsWith(`${repository}/`)) {
    const rest = address.slice(repository.length + 1);
    const file = /^(?:blob|tree|edit)\/main\/([^#?]*)/.exec(rest);
    if (file !== null) {
      const path = join(checkout, decodeURIComponent(file[1]));
      if (!existsSync(path)) {
        problems.push(
          `${where}: ${address} names ${relative(checkout, path)}, which this checkout does not have`,
        );
      }
      continue;
    }
    // The commit that a page was built from is not on GitHub before it is pushed.
    if (rest.startsWith("commit/")) continue;
    if (/^releases\/(download|tag)\//.test(rest) && !downloads) continue;
  }
  if (!external) continue;
  asked += 1;
  const wrong = await answer(address);
  if (wrong !== undefined) problems.push(`${where}: ${address} ${wrong}`);
}

if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(
  `${pages.length} pages: all links within the site lead somewhere${external ? `, and ${asked} addresses outside it were asked for` : ""}.`,
);
