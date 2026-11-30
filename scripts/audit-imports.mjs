// Anti-cheat guard: fails if a shipped binary can reach Windows functions
// FX must never use (reading or writing another process's memory, injecting
// code, hooking input, faking input, debugging). Checks both the PE import
// tables (normal and delay-load) and the raw bytes, so a name looked up at
// run time with GetProcAddress is caught too. Run after a build:
//   node scripts/audit-imports.mjs <exe> [<exe> ...]
// With no files it runs only the source check (cheap enough for every push).
// It also scans FX's own source for the calls that would reach the few
// allowed-but-dangerous imports below. Exit code 1 lists every hit.
// See docs/CURRENT.md, "Compatibility policy".
import { readFileSync, readdirSync } from "node:fs";
import { join, dirname, basename } from "node:path";
import { fileURLToPath } from "node:url";

const FORBIDDEN = [
  "ReadProcessMemory", "WriteProcessMemory", "VirtualAllocEx", "VirtualAlloc2", "VirtualProtectEx", "VirtualQueryEx",
  "CreateRemoteThread", "CreateRemoteThreadEx", "NtCreateThreadEx", "RtlCreateUserThread", "QueueUserAPC", "NtQueueApcThread",
  "NtReadVirtualMemory", "NtWriteVirtualMemory", "NtProtectVirtualMemory", "NtAllocateVirtualMemory", "MapViewOfFile2", "NtMapViewOfSection",
  "GetModuleFileNameExW", "GetModuleFileNameExA", "K32GetModuleFileNameExW", "K32GetModuleFileNameExA",
  "GetModuleBaseNameW", "K32GetModuleBaseNameW", "EnumProcessModules", "EnumProcessModulesEx", "K32EnumProcessModules", "K32EnumProcessModulesEx",
  "SetWindowsHookExW", "SetWindowsHookExA", "SetWinEventHook",
  "SendInput", "keybd_event", "mouse_event", "NtUserSendInput",
  "DebugActiveProcess", "DebugActiveProcessStop", "NtDebugActiveProcess",
  "SetThreadContext", "NtSetContextThread", "SuspendThread", "NtSuspendProcess",
  "ZwReadVirtualMemory", "ZwWriteVirtualMemory", "ZwProtectVirtualMemory", "ZwAllocateVirtualMemory", "ZwCreateThreadEx",
  "ZwQueueApcThread", "ZwMapViewOfSection", "ZwSuspendProcess", "ZwSetContextThread", "NtQueryVirtualMemory", "ZwQueryVirtualMemory",
  "Module32First", "Module32FirstW", "Module32Next", "Module32NextW", "Toolhelp32ReadProcessMemory",
  "Heap32First", "Heap32Next", "Heap32ListFirst", "Heap32ListNext", "AttachThreadInput",
];
const SET = new Set(FORBIDDEN);

// Imports a dependency links but FX never reaches. Keyed by name, then by a
// substring of the binary's file name. Each needs a reason and a source rule
// in SOURCE_RULES that keeps it unreachable.
const ALLOW = {
  SendInput: {
    "fx launcher":
      "tao links it for set_focus and fullscreen windows (a synthetic Alt press when Windows refuses focus) and muda for predefined Edit menu items. FX uses none of them (source rules below).",
    presentmon: "Only used with --scroll_ind, which FX never passes (source rule below).",
  },
};

// Patterns that must not appear in FX's own source.
const SOURCE_RULES = [
  [/\bSendInput\b|\bkeybd_event\b|\bmouse_event\b/, "FX never simulates input"],
  [/set_?[Ff]ullscreen|allow-set-fullscreen|\.fullscreen\(|"fullscreen"\s*:\s*true/, "tao presses Alt when it makes a window fullscreen"],
  [/\.set_focus\(/, "tauri set_focus can inject an Alt key press; use win::focus"],
  [/\bsetFocus\(/, "tauri setFocus can inject an Alt key press; use api.showMainWindow"],
  [/allow-set-focus/, "JS must not be able to call setFocus"],
  [/PredefinedMenuItem::(copy|cut|paste|select_all|undo|redo)\b/, "muda sends Ctrl+key input for these"],
  [/--scroll_ind|--hotkey/, "PresentMon presses keys with these options"],
  [/\bOpenProcess\b|PROCESS_VM_(READ|WRITE|OPERATION)|PROCESS_ALL_ACCESS|PROCESS_CREATE_THREAD|PROCESS_DUP_HANDLE/, "FX opens no process handles (procs.rs)"],
];

function u16(b, o) { return b.readUInt16LE(o); }
function u32(b, o) { return b.readUInt32LE(o); }

function cstr(b, o) {
  let e = o;
  while (e < b.length && b[e] !== 0) e++;
  return b.toString("latin1", o, e);
}

/** {dll, name} for every import and delay-load import of a PE32+/PE32 file. */
function imports(b) {
  const pe = u32(b, 0x3c);
  if (b.toString("latin1", pe, pe + 4) !== "PE\0\0") throw new Error("not a PE file");
  const coff = pe + 4;
  const nsec = u16(b, coff + 2);
  const optSize = u16(b, coff + 16);
  const opt = coff + 20;
  const pe32plus = u16(b, opt) === 0x20b;
  const dirs = opt + (pe32plus ? 112 : 96);
  const secs = [];
  for (let i = 0; i < nsec; i++) {
    const s = opt + optSize + i * 40;
    secs.push({ va: u32(b, s + 12), vsize: u32(b, s + 8), raw: u32(b, s + 20), rawSize: u32(b, s + 16) });
  }
  const off = (rva) => {
    const s = secs.find((s) => rva >= s.va && rva < s.va + Math.max(s.vsize, s.rawSize));
    return s ? rva - s.va + s.raw : -1;
  };
  const thunkSize = pe32plus ? 8 : 4;
  const readThunks = (rva) => {
    const names = [];
    for (let t = off(rva); t >= 0 && t + thunkSize <= b.length; t += thunkSize) {
      const v = pe32plus ? b.readBigUInt64LE(t) : BigInt(u32(b, t));
      if (v === 0n) break;
      const byOrdinal = pe32plus ? v >> 63n : v >> 31n;
      if (byOrdinal) names.push(`#${Number(v & 0xffffn)}`);
      else names.push(cstr(b, off(Number(v & 0x7fffffffn)) + 2));
    }
    return names;
  };
  const out = [];
  const impRva = u32(b, dirs + 8);
  if (impRva) {
    for (let d = off(impRva); d >= 0; d += 20) {
      const ilt = u32(b, d), name = u32(b, d + 12), iat = u32(b, d + 16);
      if (!ilt && !name && !iat) break;
      const dll = cstr(b, off(name));
      for (const n of readThunks(ilt || iat)) out.push({ dll, name: n });
    }
  }
  const delayRva = u32(b, dirs + 13 * 8);
  if (delayRva) {
    for (let d = off(delayRva); d >= 0; d += 32) {
      const name = u32(b, d + 4), int = u32(b, d + 16);
      if (!name) break;
      const dll = cstr(b, off(name));
      for (const n of readThunks(int)) out.push({ dll, name: n, delay: true });
    }
  }
  return out;
}

/** Forbidden names anywhere in the file as whole words (ASCII or UTF-16). */
function strings(b) {
  const hits = new Set();
  const ascii = b.toString("latin1");
  const wide = b.toString("utf16le") + b.subarray(1).toString("utf16le");
  for (const name of FORBIDDEN) {
    const re = new RegExp(`(?<![A-Za-z0-9_])${name}(?![A-Za-z0-9_])`);
    if (re.test(ascii) || re.test(wide)) hits.add(name);
  }
  return hits;
}

function allowed(name, file) {
  const rules = ALLOW[name];
  const base = basename(file).toLowerCase();
  const key = rules && Object.keys(rules).find((k) => base.includes(k));
  return key ? rules[key] : null;
}

function* walk(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) yield* walk(p);
    else yield p;
  }
}

function sourceCheck(root) {
  let hits = 0;
  const files = [
    ...walk(join(root, "src-tauri", "src")),
    ...walk(join(root, "src")),
    ...walk(join(root, "src-tauri", "capabilities")),
    join(root, "src-tauri", "tauri.conf.json"),
  ].filter((p) => /\.(rs|ts|tsx|json)$/.test(p));
  for (const f of files) {
    readFileSync(f, "utf8").split(/\r?\n/).forEach((line, i) => {
      // Comments may name these things to explain why they're not used.
      if (/^\s*(\/\/|\/\*|\*(\s|\/|$))/.test(line)) return;
      for (const [re, why] of SOURCE_RULES) {
        if (re.test(line)) {
          console.log(`  FORBIDDEN in source ${f}:${i + 1}: ${why}`);
          hits++;
        }
      }
    });
  }
  return hits;
}

// Crates that must never be in the dependency tree: process memory access,
// injection, hooking or input simulation. Catches a dependency update that
// would quietly bring one back.
const BANNED_CRATES = [
  "sysinfo", "enigo", "rdev", "inputbot", "winput", "autopilot", "mouse-rs", "mouce", "send_input",
  "dll-syringe", "injrs", "detour", "retour", "minhook", "minhook-sys", "ilhook",
  "read-process-memory", "process-memory", "proc-mem", "memflow", "vmemory", "toy-arms",
];

function crateCheck(root) {
  const lock = readFileSync(join(root, "src-tauri", "Cargo.lock"), "utf8");
  const names = new Set([...lock.matchAll(/^name = "([^"]+)"/gm)].map((m) => m[1]));
  let hits = 0;
  for (const c of BANNED_CRATES) {
    if (names.has(c)) {
      console.log(`  FORBIDDEN crate in Cargo.lock: ${c}`);
      hits++;
    }
  }
  return hits;
}

const files = process.argv.slice(2);
let failed = false;
for (const f of files) {
  const b = readFileSync(f);
  const imp = imports(b);
  const names = new Set([...imp.filter((i) => SET.has(i.name)).map((i) => i.name), ...strings(b)]);
  console.log(`${f}: ${imp.length} imports from ${new Set(imp.map((i) => i.dll.toLowerCase())).size} DLLs`);
  let bad = 0;
  for (const n of names) {
    const how = imp.find((i) => i.name === n);
    const where = how ? `import ${how.dll}!${n}${how.delay ? " (delay-load)" : ""}` : `name ${n} (possible run-time lookup)`;
    const why = allowed(n, f);
    if (why) console.log(`  allowed ${where}: ${why}`);
    else {
      console.log(`  FORBIDDEN ${where}`);
      bad++;
    }
  }
  if (bad) failed = true;
  else console.log("  ok");
}
const root = join(dirname(fileURLToPath(import.meta.url)), "..");
console.log("FX source:");
if (sourceCheck(root)) failed = true;
else console.log("  ok");
console.log("Dependencies:");
if (crateCheck(root)) failed = true;
else console.log("  ok");
process.exit(failed ? 1 : 0);
