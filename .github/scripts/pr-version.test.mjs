import test from 'node:test';
import assert from 'node:assert/strict';
import {plan} from './pr-version.mjs';

const log = '# Changelog\n\n## [v0.2.0]\n';
const base = '0.2.0\n';
const prepare = (labels, head=base, text=log) => plan(labels, base, head, text, 20, 'Fix hover');
const patch = prepare(['release:patch']).changes;
test('patch and minor', () => {
  assert.equal(patch.VERSION,'0.2.1\n');
  assert.match(patch['CHANGELOG.md'], /Fix hover \(#20\)/);
  assert.equal(plan(['release:minor'],'0.2.9','0.2.9',log,20,'New').changes.VERSION,'0.3.0\n');
});
test('skip, no label, unrelated labels and major never bump', () => {
  for (const labels of [[],['release:skip'],['bug'],['release:major']])
    assert.deepEqual(prepare(labels).changes,{});
  assert.throws(()=>plan(['release:patch'],'1.0.0','1.0.0',log,20,'New'));
  assert.throws(()=>prepare(['release:minor'],'0.3.0'));
});
test('retry, switch, cancel and conflict', () => {
  const again = labels => prepare(labels,patch.VERSION,patch['CHANGELOG.md']);
  assert.deepEqual(again(['release:patch']).changes,{});
  assert.deepEqual(again(['release:minor']),prepare(['release:minor']));
  for (const labels of [[],['release:skip'],['release:minor','release:patch']]) {
    assert.deepEqual(again(labels).changes,{VERSION:base,'CHANGELOG.md':log});
    assert.equal(again(labels).conflict,labels.length>1);
  }
});
