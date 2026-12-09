import {parseReview} from './research-review.mjs';
export const MAX_CATALOG_BYTES=2*1024*1024;
const digest=s=>typeof s==='string'&&/^[a-f0-9]{64}$/.test(s);
const genomeKey=g=>{if(typeof g?.Kind!=='string'||!['Window','Alpha','Beta','Weight'].every(k=>Number.isSafeInteger(g[k])))throw Error('Invalid candidate parameters');return JSON.stringify([g.Kind,g.Window,g.Alpha,g.Beta,g.Weight])};
const kinds=new Set(['review','frozen_selection','grade','ledger_receipt','trust_policy','dataset']);
const relations={reviews:['review','frozen_selection'],references_grade:['review','grade'],anchored_at:['review','ledger_receipt'],under_policy:['ledger_receipt','trust_policy'],evaluates:['grade','frozen_selection'],evaluated_on:['grade','dataset']};
// Display projection only. The server serves an independently pinned snapshot.
export function parseCatalog(text){
 if(typeof text!=='string'||new TextEncoder().encode(text).length>MAX_CATALOG_BYTES)throw Error('Catalogue exceeds size limit');
 const c=JSON.parse(text);
 if(c?.Schema!=='SWP-research-catalog-v1'||typeof c.Scope!=='string'||!/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$/.test(c.Scope)||!digest(c.PreviousSHA)||!Array.isArray(c.Reviews)||c.Reviews.length>64||!Array.isArray(c.Models)||c.Models.length>64||!Array.isArray(c.Nodes)||c.Nodes.length>512||!Array.isArray(c.Edges)||c.Edges.length>512)throw Error('Unsupported catalogue');
 const reviews=c.Reviews.map(r=>parseReview(JSON.stringify(r)));
 if(reviews.some(r=>r.scope!==c.Scope))throw Error('Cross-scope review');
 const slots=new Set(),runs=new Set();for(const r of c.Reviews){const key=`${r.PolicySHA}/${r.Sequence}`,run=`${r.PolicySHA}/${r.RunID}`;if(slots.has(key)||runs.has(run))throw Error('Duplicate slot or run');slots.add(key);runs.add(run)}
 const models=new Map();for(const m of c.Models){if(!digest(m?.FrozenSHA)||m.State!=='research_only'||typeof m.Candidate?.Kind!=='string'||!/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$/.test(m.Candidate.Kind)||models.has(m.FrozenSHA))throw Error('Invalid candidate');models.set(m.FrozenSHA,{kind:m.Candidate.Kind,key:genomeKey(m.Candidate)})}
 if(c.Reviews.some(r=>models.get(r.FrozenSHA)?.key!==genomeKey(r.Candidate))||[...models.keys()].some(id=>!reviews.some(r=>r.frozen===id)))throw Error('Candidate evidence mismatch');
 const nodes=new Map();for(const n of c.Nodes){if(!kinds.has(n?.Kind)||typeof n.ID!=='string'||!n.ID.startsWith(`${n.Kind}:`)||!digest(n.ID.slice(n.Kind.length+1))||nodes.has(n.ID))throw Error('Invalid evidence node');nodes.set(n.ID,n.Kind)}
 const seen=new Set();for(const e of c.Edges){const spec=Object.hasOwn(relations,e?.Kind)?relations[e.Kind]:null;const key=JSON.stringify([e?.From,e?.To,e?.Kind]);if(!spec||nodes.get(e.From)!==spec[0]||nodes.get(e.To)!==spec[1]||seen.has(key))throw Error('Invalid evidence edge');seen.add(key)}
 validateGraph(c.Reviews,nodes,c.Edges);
 return {scope:c.Scope,previous:c.PreviousSHA,reviews,models:[...models].map(([id,m])=>({id,kind:m.kind})),nodes:c.Nodes,edges:c.Edges};
}
// Verify semantic completeness, not signatures or the canonical Go review hash.
// A review node must match exactly one review's outgoing-reference tuple (as a multiset).
function validateGraph(reviews,nodes,edges){
 const expectedNodes=new Set(), expectedEdges=new Set(), tuples=new Map();
 const key=(a,b,k)=>JSON.stringify([a,b,k]);
 const node=(kind,hash)=>{const id=`${kind}:${hash}`;expectedNodes.add(id);return id};
 const add=(a,b,k)=>expectedEdges.add(key(a,b,k));
 const tuple=(f,g,h)=>JSON.stringify([f,g,h]);
 for(const r of reviews){
  const f=node('frozen_selection',r.FrozenSHA),g=node('grade',r.GradeSHA),h=node('ledger_receipt',r.Head),p=node('trust_policy',r.PolicySHA);
  const t=tuple(f,g,h);tuples.set(t,(tuples.get(t)||0)+1);
  add(g,f,'evaluates');add(h,p,'under_policy');
  for(const d of r.Datasets)add(g,node('dataset',d.Dataset.SHA),'evaluated_on');
 }
 const outgoing=new Map();
 for(const e of edges){
  if(nodes.get(e.From)==='review'){
   if(!outgoing.has(e.From))outgoing.set(e.From,new Map());
   const links=outgoing.get(e.From);if(links.has(e.Kind))throw Error('Ambiguous review edge');links.set(e.Kind,e.To);
  }else if(!expectedEdges.delete(key(e.From,e.To,e.Kind)))throw Error('Unexpected evidence relation');
 }
 for(const [id,kind] of nodes){
  if(kind!=='review'){if(!expectedNodes.delete(id))throw Error('Unexpected evidence node');continue}
  const links=outgoing.get(id);if(links?.size!==3)throw Error('Incomplete review evidence');
  const t=tuple(links.get('reviews'),links.get('references_grade'),links.get('anchored_at'));
  const count=tuples.get(t)||0;if(!count)throw Error('Review evidence mismatch');
  if(count===1)tuples.delete(t);else tuples.set(t,count-1);
 }
 if(expectedNodes.size||expectedEdges.size||tuples.size)throw Error('Incomplete evidence graph');
}
export async function readCatalogResponse(response){
 if(!response.ok)throw Error(`Catalogue unavailable (HTTP ${response.status})`);
 if(!response.body)throw Error('Missing catalogue response');
 const reader=response.body.getReader(),decoder=new TextDecoder('utf-8',{fatal:true});let size=0,text='';
 try{while(true){const {done,value}=await reader.read();if(done)break;size+=value.byteLength;if(size>MAX_CATALOG_BYTES)throw Error('Catalogue exceeds size limit');text+=decoder.decode(value,{stream:true})}text+=decoder.decode();return parseCatalog(text)}catch(error){try{await reader.cancel()}catch{/* preserve original failure */}throw error}finally{reader.releaseLock()}
}
