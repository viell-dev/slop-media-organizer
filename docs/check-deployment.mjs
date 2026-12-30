// Read the published site back: node check-deployment.mjs URL
//
// It asks for version.json at URL until that names the commit in COMMIT, as GitHub Pages can
// serve the site from before for up to ten minutes. Then every page that it lists has to name the
// same commit, in its head and in its footer.

import { setTimeout as sleep } from "node:timers/promises";

const [site] = process.argv.slice(2);
const commit = process.env.COMMIT;
if (site === undefined || !/^[0-9a-f]{40}$/.test(commit ?? "")) {
  console.error("usage: COMMIT=<commit> node check-deployment.mjs <url>");
  process.exit(1);
}
const root = site.endsWith("/") ? site : `${site}/`;
const deadline = Date.now() + 12 * 60_000;

/**
 * Read `address` until `fresh` accepts what it says, or the time is over. Each try has a query
 * of its own, so that no cache answers with what an earlier deployment left.
 */
async function readFresh(address, fresh) {
  let last;
  for (let attempt = 0; ; attempt++) {
    const response = await fetch(`${address}?v=${Date.now()}-${attempt}`, {
      headers: { "cache-control": "no-cache" },
    }).catch(() => undefined);
    if (response?.ok === true) {
      last = await response.text();
      if (fresh(last)) return last;
    }
    if (Date.now() > deadline) return last;
    await sleep(10_000);
  }
}

function record(text) {
  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}

const text = await readFresh(
  `${root}version.json`,
  (read) => record(read)?.commit === commit,
);
const deployed = record(text ?? "");
if (deployed?.commit !== commit) {
  console.error(`${root}version.json does not name ${commit} after 12 minutes`);
  process.exit(1);
}
if (!Array.isArray(deployed.pages) || deployed.pages.length === 0) {
  console.error(`${root}version.json lists no pages`);
  process.exit(1);
}

const problems = [];
const head = `<meta name="media-organizer-docs-commit" content="${commit}">`;
for (const page of deployed.pages) {
  const address = `${root}${page}`;
  const html = await readFresh(address, (read) => read.includes(head));
  if (html === undefined) problems.push(`${address} does not answer`);
  else if (!html.includes(head)) problems.push(`${address} is not from ${commit}`);
  else if (!html.includes(`/commit/${commit}"`)) {
    problems.push(`The footer of ${address} does not name ${commit}`);
  }
}
if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(
  `${root} serves Media Organizer ${deployed.version} from ${commit} on all ${deployed.pages.length} pages.`,
);
