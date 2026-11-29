import { execFileSync } from "node:child_process";
import { canonicalCommand } from "./inventory-cli-evidence.mjs";

const help = (binary, args) => execFileSync(binary, [...args, "--help"], {
  encoding: "utf8", timeout: 15000, env: { ...process.env, NO_COLOR: "1", COLUMNS: "160" },
});

export function parseHelp(text) {
  const commands = [];
  const flags = new Map();
  let section;
  for (const line of text.split(/\r?\n/)) {
    if (/^\S/.test(line)) section = line.trim();
    if (section === "Options:") {
      const option = /^  (-\S.*?)\s{2,}\S.*$/.exec(line)?.[1];
      if (option) {
        const flagsHere = [...option.matchAll(/(?:^|,\s*)(--?[A-Za-z][\w-]*)/g)].map((m) => m[1]);
        if (flagsHere.length) flags.set(flagsHere.at(-1), option);
      }
    }
    if (section === "Commands:") {
      const cmd = /^  ([a-z][a-z0-9-]*(?:\|[a-z][a-z0-9-]*)*)(?=\s|$)/.exec(line)?.[1];
      if (cmd) commands.push(...cmd.split("|"));
    }
  }
  return { commands, flags };
}

export function commandId(command) {
  if (command === "app") return "cli.root";
  if (!command.startsWith("app ")) throw new Error("Invalid app command: " + command);
  return "cli." + command.slice("app ".length).replaceAll(" ", ".");
}

export function crawl(binary, extra = []) {
  const result = new Map();
  function visit(args) {
    const text = help(binary, args);
    const parsed = parseHelp(text);
    if (!text.startsWith("Usage:")) throw new Error("Missing usage for app " + args.join(" "));
    const cmd = ["app", ...args].join(" ");
    result.set(cmd, { ...parsed, usage: text.split(/\r?\n/)[0] });
    // The synthetic help command only redisplays the parent's help.
    for (const name of parsed.commands.filter((name) => name !== "help")) visit([...args, name]);
  }
  visit([]);
  for (const args of extra) {
    if (!result.has(["app", ...args].join(" "))) visit(args);
  }
  return result;
}

export function reconcile(crawled, snapshot) {
  for (const line of snapshot.trim().split(/\r?\n/)) {
    const [raw, options] = line.split("::");
    if (options === undefined) throw new Error("Invalid command crawl line: " + line);
    const command = canonicalCommand(raw.trim());
    if (command.endsWith(" help")) continue;
    const live = crawled.get(command);
    if (!live) throw new Error("Snapshot command is absent from live help: " + command);
    for (const flag of options.matchAll(/--[\w-]+/g)) {
      if (!live.flags.has(flag[0]))
        throw new Error("Snapshot flag is absent from live help: " + command + " " + flag[0]);
    }
  }
}
