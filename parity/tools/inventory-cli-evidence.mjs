import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { evidence, location } from "./inventory-lib.mjs";
import { APP_CLI_NAME } from "../../tools/format-ids.mjs";

export function readSnapshot(directory, name) {
  const current = join(directory, name);
  const historicalName = name.replace(/^app-/, `${APP_CLI_NAME}-`);
  const file = existsSync(current) || historicalName === name ? current : join(directory, historicalName);
  return readFileSync(file);
}

export function canonicalCommand(command) {
  return command === APP_CLI_NAME ? "app" : command.startsWith(APP_CLI_NAME + " ") ? "app " + command.slice(APP_CLI_NAME.length + 1) : command;
}

export function commandSnapshotLines(source) {
  return new Map([...source.matchAll(/^([^\r\n]+)::[^\r\n]*$/gm)].map((line) => {
    const rawCommand = line[1].trim();
    return [canonicalCommand(rawCommand), { line: line[0], rawCommand, offset: line.index }];
  }));
}

function editorName(word, offset, text) {
  if (word === word.toUpperCase()) return "THE REFERENCE EDITOR";
  const before = text.slice(0, offset);
  if (before.endsWith("The ")) return "reference editor";
  if (offset === 0 || /[.!?]\s+$/.test(before)) return "The reference editor";
  return "the reference editor";
}
const replaceEditor = (word, ...args) => editorName(word, args.at(-2), args.at(-1));

export function normalizeEvidenceText(text, appName, executable, bundleExt) {
  const escapedName = appName.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const escapedExecutable = executable.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return text
    .replace(new RegExp(`(?<=usage: )${escapedExecutable}(?![A-Za-z0-9_-])`, "gi"), "bundle")
    .replaceAll(bundleExt, ".bundle")
    .replace(new RegExp(`(?<![A-Z0-9_])${escapedName.toUpperCase()}_HOME(?![A-Z0-9_])`, "g"), "BUNDLE_HOME")
    .replace(new RegExp(`\\b(a) ${escapedName} (bundle|project)`, "gi"), "$1 bundle")
    .replace(new RegExp(`\\b${escapedName} (bundle|project)(s?)\\b`, "gi"), "bundle$2")
    .replace(new RegExp(`\\b${escapedName} \\d+\\.\\d+(\\.\\d+)?`, "gi"), replaceEditor)
    .replace(new RegExp(escapedName, "gi"), replaceEditor)
    .replace(new RegExp(`(?<![\\w.])${APP_CLI_NAME}(?![\\w-])`, "gi"), "app");
}

export const publicQuote = normalizeEvidenceText;

export function publicSkillTopic(folder, appName) {
  return folder === appName.toLowerCase() ? "reference" : folder;
}

export function publicSkillRef(ref, folder, appName) {
  return folder === appName.toLowerCase() ? ref.replace(`/${folder}/`, "/bundle/") : ref;
}

export function publicEvidenceRef(sourceRef, outputRef, locatedRef) {
  return outputRef + locatedRef.slice(sourceRef.length);
}

export function publicLocation(kind, sourceRef, outputRef, source, index, rawQuote, appName, executable, bundleExt) {
  const located = location(kind, sourceRef, source, index, rawQuote);
  const ref = publicEvidenceRef(sourceRef, outputRef, located.ref);
  return evidence(kind, ref, normalizeEvidenceText(rawQuote, appName, executable, bundleExt));
}
