// Ported from app/vendor/labnoteo/src/csvSnapshot.ts:1-10 sha256:45dd3f84fee61f35
// labnoteO 0.143.0, Apache-2.0.
// Changes: LabnoteFs from @labnoteo/core is kept; the app passes host.fs (the editor-aware AppFs, which is one).
import type { LabnoteFs } from '@labnoteo/core';

/** Raw text, null for an absent path, or undefined when it could not be read. */
export async function csvSnapshot(fs: LabnoteFs, path: string): Promise<string | null | undefined> {
  try {
    return await fs.exists(path) ? await fs.read(path) : null;
  } catch {
    return undefined;
  }
}
