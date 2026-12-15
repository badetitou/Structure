// Fetch-based GitHub pipeline: PR metadata, diff and head sources (three API calls);
// the base sources only when the diff cannot rebuild them (`fetchBaseSources`). No `chrome.*`.
// Plain TS so Node (type stripping) can import it from scripts/try-pr.mjs.

import { PrError, apiHeaders, compareUrl, githubError, prUrl, tarballUrl } from "./github.ts";
import type { PrRef } from "./github.ts";
import { SOURCE_EXTENSIONS } from "./sources.generated.ts";
import { readTar } from "./tar.ts";
import type { TarFile } from "./tar.ts";

export interface PrData {
  base: string;
  head: string;
  diff: string;
  files: TarFile[];
}

export interface FetchOptions {
  token?: string;
  fetch?: typeof fetch;
  onProgress?: (text: string) => void;
}

/** GET on api.github.com. The token is attached here, to api.github.com URLs only; the redirect to codeload gets none from us. */
function getter(opts: FetchOptions) {
  const f = opts.fetch ?? fetch;
  return async (url: string, accept: string, what: string): Promise<Response> => {
    let res: Response;
    try {
      res = await f(url, { headers: apiHeaders(opts.token, accept) });
    } catch (e) {
      throw new PrError("network", `Network error while fetching the ${what}: ${String(e)}`);
    }
    if (!res.ok) throw githubError(res, what);
    return res;
  };
}

/** The source files of the repository at `sha` (one API call: its tarball). */
export async function fetchSources(ref: PrRef, sha: string, opts: FetchOptions = {}): Promise<TarFile[]> {
  const say = opts.onProgress ?? (() => {});
  const tar = await getter(opts)(tarballUrl(ref, sha), "application/vnd.github+json", "sources");
  if (!tar.body) throw new PrError("http", "GitHub returned an empty archive.");
  const stream = tar.body.pipeThrough(new DecompressionStream("gzip")) as ReadableStream<Uint8Array>;
  say("Reading archive…");
  return readTar(stream, { extensions: SOURCE_EXTENSIONS });
}

/** The source files of the PR's base side: the merge base of `base` and `head` (the commit
 * GitHub's PR diff is taken against, not the base branch's tip), then its tarball. Two API calls. */
export async function fetchBaseSources(ref: PrRef, base: string, head: string, opts: FetchOptions = {}): Promise<TarFile[]> {
  const cmp = (await (await getter(opts)(compareUrl(ref, base, head), "application/vnd.github+json", "comparison")).json()) as {
    merge_base_commit?: { sha?: string };
  };
  const sha = cmp.merge_base_commit?.sha;
  if (!sha) throw new PrError("http", "Unexpected GitHub response: no merge base.");
  return fetchSources(ref, sha, opts);
}

export async function fetchPr(ref: PrRef, opts: FetchOptions = {}): Promise<PrData> {
  const say = opts.onProgress ?? (() => {});
  const get = getter(opts);

  say("Fetching pull request…");
  const pr = (await (await get(prUrl(ref), "application/vnd.github+json", "pr")).json()) as {
    base?: { sha?: string };
    head?: { sha?: string };
  };
  const base = pr.base?.sha;
  const head = pr.head?.sha;
  if (!base || !head) throw new PrError("http", "Unexpected GitHub response: no base/head sha.");

  say("Fetching diff…");
  const diff = await (await get(prUrl(ref), "application/vnd.github.diff", "diff")).text();

  say("Downloading sources…");
  const files = await fetchSources(ref, head, opts);
  say(`Read ${files.length} source files`);
  return { base, head, diff, files };
}
