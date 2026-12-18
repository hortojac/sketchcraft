// The Ruby tests run SketchUp scripts under Node (Opal in a vm) and read fixture files; @types/node isn't a
// dependency of the app, so the few calls they use are declared here.
declare module "node:fs" {
  const fs: {
    readFileSync(p: string, enc: "utf8"): string;
    readFileSync(p: string): Uint8Array;
    readdirSync(p: string, o: { withFileTypes: true }): { name: string; isDirectory(): boolean }[];
    readdirSync(p: string): string[];
    mkdtempSync(prefix: string): string;
    rmSync(p: string, o: { recursive: boolean; force: boolean }): void;
    mkdirSync(p: string, o?: { recursive: boolean }): void;
    writeFileSync(p: string, data: string): void;
    symlinkSync(target: string, p: string): void;
    existsSync(p: string): boolean;
    statSync(p: string): { size: number };
  };
  export default fs;
}
declare module "node:os" {
  const os: { tmpdir(): string };
  export default os;
}
declare module "node:path" {
  const path: { resolve(...p: string[]): string; join(...p: string[]): string; relative(a: string, b: string): string };
  export default path;
}
declare module "node:vm" {
  type Context = Record<string, unknown>;
  const vm: { createContext(o: Context): Context; runInContext(code: string, ctx: Context): unknown; runInNewContext(code: string, ctx: Context): unknown };
  export default vm;
  export type { Context };
}
declare const __dirname: string;
declare const process: { env: Record<string, string | undefined> };
declare module "node:child_process" {
  interface ChildProcessWithoutNullStreams {
    stdin: { write(s: string): boolean };
    stdout: unknown;
    kill(): boolean;
  }
  function spawn(cmd: string, args: string[], o: { stdio: string[] }): ChildProcessWithoutNullStreams;
  export { spawn };
  export type { ChildProcessWithoutNullStreams };
}
declare module "node:readline" {
  const readline: { createInterface(o: { input: unknown }): { on(ev: "line", f: (l: string) => void): void } };
  export default readline;
}
