import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {parseReview,MAX_REVIEW_BYTES} from '../src/research-review.mjs';
const raw=readFileSync(new URL('../../docs/releases/v0.9.0-dev.5/public-demo/review.json',import.meta.url),'utf8');
test('loads real public projection without granting trust',()=>{const r=parseReview(raw);assert.equal(r.datasets.length,3);assert.equal(r.decision,'request_research');assert.equal(r.datasets[0].metrics.length,3);assert.equal(r.verified,undefined)});
test('blocks promotion and invalid structure',()=>{const r=JSON.parse(raw);r.Decision='promote';assert.throws(()=>parseReview(JSON.stringify(r)));r.Decision='reject';r.Datasets[0].Horizons[0].Candidate.MAE=-1;assert.throws(()=>parseReview(JSON.stringify(r)))});
test('bounds inputs and rejects malformed JSON',()=>{assert.throws(()=>parseReview(' '.repeat(MAX_REVIEW_BYTES+1)));assert.throws(()=>parseReview('{'));assert.throws(()=>parseReview('null'))});
