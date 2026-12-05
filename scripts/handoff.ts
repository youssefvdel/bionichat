#!/usr/bin/env bun
/**
 * Read the handoff channel (see `handoff/README.md`).
 *
 *   bun scripts/handoff.ts list            open and working files, oldest first
 *   bun scripts/handoff.ts list --all      every file, whatever its status
 *   bun scripts/handoff.ts show <path>     one file, field by field
 *
 * A malformed file is reported with its path and what is missing, and makes the
 * command exit non-zero — a message that cannot be parsed must not look like an
 * empty box.
 */

import { readFileSync } from "node:fs";
import { join, relative } from "node:path";

const root = join(import.meta.dir, "..");
const boxes = ["inbox", "outbox"] as const;
const statuses = new Set(["open", "working", "done", "blocked"]);
const required = ["id", "from", "to", "created", "status", "subject", "body"] as const;

type Handoff = Record<string, unknown> & { id: string; status: string; subject: string; created: string };

function parse(path: string): Handoff | string {
    let text: string;
    try {
        text = readFileSync(path, "utf8");
    } catch (error) {
        return `${path}: cannot read (${(error as Error).message})`;
    }
    let value: unknown;
    try {
        value = Bun.YAML.parse(text);
    } catch (error) {
        return `${path}: not valid YAML (${(error as Error).message})`;
    }
    if (!value || typeof value !== "object" || Array.isArray(value)) {
        return `${path}: the file holds no mapping`;
    }
    const entry = value as Record<string, unknown>;
    const missing = required.filter((key) => entry[key] === undefined || entry[key] === null || entry[key] === "");
    if (missing.length) return `${path}: missing ${missing.join(", ")}`;
    if (!statuses.has(String(entry.status))) {
        return `${path}: status is "${entry.status}", not one of ${[...statuses].join("/")}`;
    }
    const stem = path.split(/[\\/]/).pop()!.replace(/\.ya?ml$/, "");
    if (String(entry.id) !== stem) {
        return `${path}: id "${entry.id}" does not match the file name`;
    }
    return entry as Handoff;
}

function files(dir: string): string[] {
    try {
        return [...new Bun.Glob("*.y*ml").scanSync({ cwd: dir, onlyFiles: true })].map((name) =>
            join(dir, name),
        );
    } catch {
        return [];
    }
}

function list(all: boolean): number {
    const found: { file: string; entry: Handoff; problem?: string }[] = [];
    let failed = 0;
    for (const box of boxes) {
        for (const path of files(join(root, "handoff", box))) {
            const parsed = parse(path);
            if (typeof parsed === "string") {
                console.error(parsed);
                failed += 1;
                continue;
            }
            if (!all && !["open", "working"].includes(String(parsed.status))) continue;
            found.push({ file: relative(root, path), entry: parsed });
        }
    }
    found.sort((a, b) => String(a.entry.created).localeCompare(String(b.entry.created)));
    for (const { file, entry } of found) {
        const line = `${String(entry.status).padEnd(8)} ${String(entry.created).padEnd(25)} ${file}  ${entry.subject}`;
        console.log(String(entry.status) === "blocked" ? `! ${line}` : line);
    }
    if (!found.length && !failed) console.log("handoff: nothing open");
    return failed ? 1 : 0;
}

function show(path: string): number {
    const parsed = parse(path);
    if (typeof parsed === "string") {
        console.error(parsed);
        return 1;
    }
    console.log(`${parsed.subject}`);
    console.log(`${parsed.from} -> ${parsed.to}   ${parsed.status}   ${parsed.created}`);
    if (parsed.reply_to) console.log(`reply to ${parsed.reply_to}`);
    const files = parsed.files as string[] | null | undefined;
    if (files?.length) {
        console.log("files:");
        for (const file of files) console.log(`  ${file}`);
    }
    console.log("\n" + String(parsed.body).trimEnd());
    const acceptance = parsed.acceptance as string[] | null | undefined;
    if (acceptance?.length) {
        console.log("\nacceptance:");
        for (const line of acceptance) console.log(`  ${line}`);
    }
    if (parsed.notes) console.log("\nnotes:\n" + String(parsed.notes).trimEnd());
    return 0;
}

const [command, argument] = process.argv.slice(2);
if (command === "list") {
    process.exit(list(process.argv.includes("--all")));
} else if (command === "show" && argument) {
    process.exit(show(argument));
} else {
    console.error("usage: bun scripts/handoff.ts list [--all] | show <path>");
    process.exit(2);
}
