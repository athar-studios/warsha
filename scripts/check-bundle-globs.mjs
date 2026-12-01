#!/usr/bin/env node
// Offline guard for the desktop bundle workflows (D-RN-CI-GLOB-1).
//  1. Linux bundle globs must be case-correct: Tauri names bundles after
//     productName "Warsha", so they are Warsha_<ver>_amd64.{deb,AppImage}.
//  2. desktop-bundle.yml's validate step must not call bare `sha256sum`
//     (macOS runners only ship `shasum`); it needs a `command -v` guard with
//     a `shasum -a 256` fallback.
// No dependencies; works on the workflow text so it runs without node_modules.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const FILES = ['.github/workflows/desktop-bundle.yml', '.github/workflows/release.yml'];

export function checkGlobs(name, text) {
  const errors = [];
  const found = { deb: 0, AppImage: 0 };
  for (const [i, line] of text.split('\n').entries()) {
    if (line.trimStart().startsWith('#')) continue;
    const m = line.match(/(\S*_\*_amd64\.(deb|AppImage))\s*$/);
    if (!m) continue;
    found[m[2]] += 1;
    const base = m[1].split('/').pop();
    if (!base.startsWith('Warsha_')) {
      errors.push(`${name}:${i + 1}: linux glob must start with 'Warsha_' (case-sensitive), got '${base}'`);
    }
  }
  for (const ext of ['deb', 'AppImage']) {
    if (found[ext] === 0) errors.push(`${name}: no *_amd64.${ext} glob found`);
  }
  return errors;
}

export function checkSha(name, text) {
  const lines = text.split('\n');
  const start = lines.findIndex((l) => /-\s*name:\s*Validate bundles/.test(l));
  if (start < 0) return [`${name}: 'Validate bundles' step not found`];
  let end = lines.length;
  for (let i = start + 1; i < lines.length; i++) {
    if (/^\s*-\s*name:/.test(lines[i])) {
      end = i;
      break;
    }
  }
  const step = lines.slice(start, end).filter((l) => !l.trimStart().startsWith('#')).join('\n');
  const errors = [];
  if (!/command -v sha256sum/.test(step)) {
    errors.push(`${name}: validate step calls sha256sum without a 'command -v sha256sum' guard`);
  }
  if (!/shasum -a 256/.test(step)) {
    errors.push(`${name}: validate step has no 'shasum -a 256' fallback (macOS has no sha256sum)`);
  }
  return errors;
}

export function runAll(read) {
  const errors = [];
  for (const f of FILES) errors.push(...checkGlobs(f, read(f)));
  errors.push(...checkSha(FILES[0], read(FILES[0])));
  return errors;
}

function selfTest(read) {
  const bundle = read(FILES[0]);
  const bad = [
    checkGlobs('x', bundle.replace(/\*\*\/Warsha_\*_amd64\.deb/, '**/warsha_*_amd64.deb')),
    checkGlobs('x', read(FILES[1]).replace('Warsha_*_amd64.AppImage', 'warsha_*_amd64.AppImage')),
    checkSha('x', bundle.replace(/if command -v sha256sum[\s\S]*?\n\s*fi\n/, 'sha=$(sha256sum "$f")\n')),
  ];
  return bad.every((e) => e.length > 0);
}

const read = (f) => fs.readFileSync(path.join(root, f), 'utf8');
const errors = runAll(read);
if (!selfTest(read)) errors.push('self-test: mutated workflows were not detected');
if (errors.length) {
  for (const e of errors) console.error(`FAIL ${e}`);
  process.exit(1);
}
console.log(`check-bundle-globs: OK (${FILES.length} workflows, ubuntu globs Warsha_*, sha256 fallback present, mutation self-test passed)`);
