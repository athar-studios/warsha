#!/usr/bin/env node
// scripts/check-single-version.mjs — fail when a package that must resolve to ONE version appears
// with several versions in pnpm-lock.yaml.
//
// Usage:
//   node scripts/check-single-version.mjs               check ./pnpm-lock.yaml (repo root)
//   node scripts/check-single-version.mjs --self-test   verify the detector on in-memory lockfiles
//
// Why: duplicate copies of a type-only package (csstype) make otherwise identical
// `CSSProperties` types unassignable to each other (TS2322). The root package.json pins csstype
// through pnpm.overrides; this check fails if the lockfile ever carries a second version anyway.
// Add a package name to SINGLE_VERSION_PACKAGES to extend the guard. No dependencies.

import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const SINGLE_VERSION_PACKAGES = ['csstype'];

// Versions of every `packages:` entry named `name`, de-duplicated, in lockfile order.
// Keys look like `  csstype@3.2.3:` or `  '@scope/name@1.0.0':` (two-space indent, optionally quoted).
export function versionsOf(lockText, name) {
  const found = [];
  let inPackages = false;
  for (const line of lockText.split(/\r?\n/)) {
    if (/^\S/.test(line)) {
      inPackages = /^packages:\s*$/.test(line);
      continue;
    }
    if (!inPackages) continue;
    const m = /^ {2}(['"]?)(.+?)\1:\s*$/.exec(line);
    if (!m) continue;
    const key = m[2];
    const at = key.lastIndexOf('@');
    if (at <= 0 || key.slice(0, at) !== name) continue;
    const version = key.slice(at + 1);
    if (!found.includes(version)) found.push(version);
  }
  return found;
}

// Returns one message per package that resolves to more than one version.
export function findDuplicates(lockText, names = SINGLE_VERSION_PACKAGES) {
  const problems = [];
  for (const name of names) {
    const versions = versionsOf(lockText, name);
    if (versions.length > 1) problems.push(`${name} resolves to ${versions.length} versions: ${versions.join(', ')}`);
  }
  return problems;
}

function selfTest() {
  const lock = (...versions) =>
    ['lockfileVersion: \'9.0\'', '', 'packages:', '']
      .concat(versions.flatMap((v) => [`  csstype@${v}:`, '    resolution: {integrity: sha512-x}', '']))
      .concat(["  '@scope/csstype@9.9.9':", '    resolution: {integrity: sha512-y}', '', 'snapshots:', '', '  csstype@0.0.1: {}', ''])
      .join('\n');
  const failures = [];
  const dup = findDuplicates(lock('3.2.3', '3.2.4'));
  if (dup.length !== 1 || !dup[0].includes('3.2.3') || !dup[0].includes('3.2.4')) {
    failures.push(`two csstype versions not detected: ${JSON.stringify(dup)}`);
  }
  const one = findDuplicates(lock('3.2.3'));
  if (one.length !== 0) failures.push(`single csstype version flagged: ${JSON.stringify(one)}`);
  if (findDuplicates(lock('3.2.3', '3.2.4'), ['other-pkg']).length !== 0) {
    failures.push('unlisted package was checked');
  }
  if (failures.length) {
    for (const f of failures) console.error(`self-test FAIL: ${f}`);
    return 1;
  }
  console.log('check-single-version self-test: ok (duplicate detected, single version passes)');
  return 0;
}

function main() {
  if (process.argv.includes('--self-test')) return selfTest();
  const root = join(dirname(fileURLToPath(import.meta.url)), '..');
  const problems = findDuplicates(readFileSync(join(root, 'pnpm-lock.yaml'), 'utf8'));
  if (problems.length) {
    for (const p of problems) console.error(`single-version FAIL: ${p}`);
    console.error('Pin the package in package.json "pnpm.overrides" and regenerate pnpm-lock.yaml.');
    return 1;
  }
  console.log(`single-version ok: ${SINGLE_VERSION_PACKAGES.join(', ')} resolve to one version each`);
  return 0;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) process.exit(main());
