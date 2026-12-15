// Types of the wasm-pack output (crates/wasm/pkg), reached through the `@wasm` alias
// so that `npm run check` does not need the pkg to be built.
declare module "@wasm/structure_wasm.js" {
  export class PrAnalysis {
    constructor(files: string, diff: string, project: string, base: string, head: string, baseFiles?: string);
    impact(): string;
    symbol_graph(limit?: number): string;
    cell_symbols(cells: string, offset: number, limit: number): string;
  }
  /** Why the base cannot be rebuilt from the diff, else undefined. */
  export function base_problem(files: string, diff: string): string | undefined;
  export default function init(opts: { module_or_path: string | URL }): Promise<unknown>;
}
