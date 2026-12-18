import test from 'node:test';
import assert from 'node:assert/strict';
import { plan } from './pr-version.mjs';

const log = '# Changelog\n\n## [v0.2.0]\n';
const base = '0.2.0\n';
const cargoToml = '[package]\nname = "gogoisland"\nversion = "0.2.0"\n';
const cargoLock = '[[package]]\nname = "gogoisland"\nversion = "0.2.0"\n';
const prepare = (labels, head = base, text = log, toml = cargoToml, lock = cargoLock) =>
  plan(labels, base, head, text, 20, 'Fix hover', toml, lock);

const patch = prepare(['release:patch']).changes;

test('patch and minor sync VERSION, Cargo.toml, Cargo.lock, and CHANGELOG.md', () => {
  assert.equal(patch.VERSION, '0.2.1\n');
  assert.match(patch['Cargo.toml'], /version = "0\.2\.1"/);
  assert.match(patch['Cargo.lock'], /name = "gogoisland"\nversion = "0\.2\.1"/);
  assert.match(patch['CHANGELOG.md'], /Fix hover \(#20\)/);
  const minor = plan(['release:minor'], '0.2.9', '0.2.9', log, 20, 'New', cargoToml, cargoLock).changes;
  assert.equal(minor.VERSION, '0.3.0\n');
  assert.match(minor['Cargo.toml'], /version = "0\.3\.0"/);
  assert.match(minor['Cargo.lock'], /version = "0\.3\.0"/);
});

test('skip, no label, unrelated labels and major never bump', () => {
  for (const labels of [[], ['release:skip'], ['bug'], ['release:major']]) {
    assert.deepEqual(prepare(labels).changes, {});
  }
  assert.throws(() => plan(['release:patch'], '1.0.0', '1.0.0', log, 20, 'New'));
  assert.throws(() => prepare(['release:minor'], '0.3.0'));
});

test('retry, switch, cancel and conflict', () => {
  const again = labels =>
    prepare(labels, patch.VERSION, patch['CHANGELOG.md'], patch['Cargo.toml'], patch['Cargo.lock']);
  assert.deepEqual(again(['release:patch']).changes, {});
  assert.deepEqual(again(['release:minor']), prepare(['release:minor']));
  for (const labels of [[], ['release:skip'], ['release:minor', 'release:patch']]) {
    assert.deepEqual(again(labels).changes, {
      VERSION: base,
      'Cargo.toml': cargoToml,
      'Cargo.lock': cargoLock,
      'CHANGELOG.md': log,
    });
    assert.equal(again(labels).conflict, labels.length > 1);
  }
});
