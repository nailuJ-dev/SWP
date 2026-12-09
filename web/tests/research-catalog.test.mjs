import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {parseCatalog,readCatalogResponse,MAX_CATALOG_BYTES} from '../src/research-catalog.mjs';
const fixture=readFileSync(new URL('../../docs/releases/v0.9.0-dev.6/public-catalog/catalog2.json',import.meta.url),'utf8');
test('catalogue projection from actual signed research fixture',()=>{
 const c=parseCatalog(fixture);assert.equal(c.scope,'public-demo');assert.equal(c.reviews.length,2);assert.equal(c.models.length,1);assert.equal(c.nodes.length,10);assert.equal(c.edges.length,12);
});
test('reject scope, activation, broken or duplicate edges',()=>{
 for(const modify of [c=>c.Reviews[0].Scope='other',c=>c.Models[0].State='active',c=>c.Edges[0].To='missing',c=>c.Edges.push(c.Edges[0]),c=>c.Edges[0].Kind='toString',c=>c.Reviews.push(c.Reviews[0])]){const c=JSON.parse(fixture);modify(c);assert.throws(()=>parseCatalog(JSON.stringify(c)))}
});
test('response stream bounded and non-200 rejected',async()=>{
 assert.equal((await readCatalogResponse(new Response(fixture))).scope,'public-demo');
 await assert.rejects(readCatalogResponse(new Response('',{status:403})));
 await assert.rejects(readCatalogResponse(new Response(' '.repeat(MAX_CATALOG_BYTES+1))));
});
test('reject reused run and repeated dataset identity',()=>{
 for(const modify of [c=>c.Reviews[1].RunID=c.Reviews[0].RunID,c=>c.Reviews[0].Datasets[1].Dataset.ID=c.Reviews[0].Datasets[0].Dataset.ID,c=>c.Reviews[0].Datasets[1].Dataset.SHA=c.Reviews[0].Datasets[0].Dataset.SHA]){
  const c=JSON.parse(fixture);modify(c);assert.throws(()=>parseCatalog(JSON.stringify(c)));
 }
});
test('malformed UTF-8 aborts the upstream body',async()=>{
 let cancelled=false;
 const stream=new ReadableStream({start(controller){controller.enqueue(new Uint8Array([0xff]));},cancel(){cancelled=true;}});
 await assert.rejects(readCatalogResponse(new Response(stream)));
 assert.equal(cancelled,true);
});
test('reject missing, extraneous and semantically misbound graph evidence',()=>{
 for(const modify of [
  c=>{c.Nodes=[];c.Edges=[]},
  c=>c.Edges.pop(),
  c=>c.Nodes.push({Kind:'dataset',ID:'dataset:'+'f'.repeat(64)}),
  c=>{const e=c.Edges.find(e=>e.Kind==='anchored_at'); const other=c.Edges.find(x=>x.Kind==='anchored_at'&&x.To!==e.To); e.To=other.To},
  c=>{const e=c.Edges.find(e=>e.Kind==='evaluated_on');const n={Kind:'dataset',ID:'dataset:'+'f'.repeat(64)};c.Nodes.push(n);e.To=n.ID},
 ]){const c=JSON.parse(fixture);modify(c);assert.throws(()=>parseCatalog(JSON.stringify(c)))}
});
test('reject inconsistent complete genome, not just model kind',()=>{
 for(const modify of [c=>c.Models[0].Candidate.Alpha++,c=>c.Reviews[1].Candidate.Weight++,c=>delete c.Models[0].Candidate.Window]){const c=JSON.parse(fixture);modify(c);assert.throws(()=>parseCatalog(JSON.stringify(c)))}
});
