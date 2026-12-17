// The bug report the debugger copies: plain Markdown, in English (it is for an issue on GitHub). What the window shows, and
// nothing more: no model, and file names and paths taken out where they can be told (`clean` in log.ts). A name the person gave
// a part can be in a message, so the window asks them to read it before they post it.
import { commandLine, commands, problems, waiting, type DebugEvent } from "./log";

export interface About {
  version: string;
  platform: string;
  language: string;
  window: string;
  graphics: string;
  model: string;
}
/** GitHub takes 65,536 characters in an issue. */
const MOST = 60_000;
const PROBLEMS = 40;
const COMMANDS = 60;

export const clock = (at: number) => new Date(at).toISOString().slice(11, 23);

const block = (lines: string[]) => "```\n" + lines.join("\n").replace(/```/g, "'''") + "\n```";

function problemLines(e: DebugEvent): string[] {
  const times = e.count > 1 ? ` (${e.count} times, last ${clock(e.last)})` : "";
  const about = e.command ? ` #${e.command} ${Math.round(e.ms ?? 0)} ms` : "";
  return [`${clock(e.at)} ${e.severity.toUpperCase()} ${e.subsystem}${about}${times}`, ...e.text.split("\n").map((l) => `    ${l}`), ...(e.before?.length ? [`    before it: ${e.before.join(", ")}`] : [])];
}

export function report(a: About, now = Date.now()): string {
  const head = [`**SketchCraft ${a.version}**`, "", `- System: ${a.platform}`, `- Window: ${a.window}, ${a.language}`, `- Graphics: ${a.graphics}`, `- Model: ${a.model}`, `- Reported: ${new Date(now).toISOString()} (times below are UTC)`, ""];
  // newest first, so what is cut off for length is the oldest
  const bad = problems.list.slice(-PROBLEMS).reverse();
  const run = commands.list.slice(-COMMANDS).reverse();
  const still = [...waiting].map(([id, c]) => `#${id} ${c.name}: ${Math.round((now - c.at) / 1000)} s so far`);
  const rest = [
    `**Problems** (newest first, ${bad.length} of ${problems.list.length + problems.dropped})`,
    block(bad.length ? bad.flatMap(problemLines) : ["none"]),
    ...(still.length ? ["**Still running**", block(still.slice(0, 20))] : []),
    `**Last commands** (newest first)`,
    block(run.length ? run.map((e) => `${clock(e.at)} ${commandLine(e)}`) : ["none"]),
  ];
  const text = [...head, ...rest].join("\n");
  return text.length <= MOST ? text : `${text.slice(0, MOST)}\n\`\`\`\n(cut here)`;
}
