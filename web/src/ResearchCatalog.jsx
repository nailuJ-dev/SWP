import React,{useEffect,useRef,useState} from 'react';
import {readCatalogResponse} from './research-catalog.mjs';
export default function ResearchCatalog({token}){
 const [catalog,setCatalog]=useState(null),[error,setError]=useState(''),[busy,setBusy]=useState(false);
 const pending=useRef(null);
 useEffect(()=>()=>{pending.current?.abort()},[]);
 async function load(){
  pending.current?.abort();const controller=new AbortController();pending.current=controller;
  setCatalog(null);setError('');setBusy(true);
  try{const response=await fetch('/api/v1/research/catalog',{headers:{authorization:`Bearer ${token}`},cache:'no-store',redirect:'error',signal:controller.signal});const data=await readCatalogResponse(response);if(pending.current===controller&&!controller.signal.aborted)setCatalog(data)}
  catch(e){if(!controller.signal.aborted&&pending.current===controller)setError(e.message)}
  finally{if(!controller.signal.aborted&&pending.current===controller)setBusy(false)}
 }
 return <section className="research-review" aria-labelledby="catalog-heading">
  <h3 id="catalog-heading">Research catalogue — model and evidence graph</h3>
  <p>Operator-pinned server snapshot; no browser signature verification, production model activation or world-state mutation.</p>
  <button disabled={!token||busy} onClick={load}>{busy?'Loading…':'Load research catalogue'}</button>
  {error&&<p role="alert">{error}</p>}
  {catalog&&<div aria-live="polite"><p>Scope: <strong>{catalog.scope}</strong> · {catalog.reviews.length} reviews · {catalog.models.length} candidate(s) · {catalog.nodes.length} nodes · {catalog.edges.length} relations.</p>
   <h4>Research-only candidate registry</h4><ul>{catalog.models.map(m=><li key={m.id}>{m.kind} — research only <code>{m.id}</code></li>)}</ul>
   <h4>Research decisions</h4><ul>{catalog.reviews.map(r=><li key={`${r.head}/${r.sequence}`}>{r.run}: <strong>{r.decision}</strong> — {r.reason}</li>)}</ul>
   <details><summary>Evidence graph relations</summary><ul>{catalog.edges.map(e=><li key={JSON.stringify([e.From,e.To,e.Kind])}><code>{e.From}</code> — {e.Kind} → <code>{e.To}</code></li>)}</ul></details>
   <p>This catalogue cannot change the production champion. These are research evidence references, not verified physical observations.</p>
  </div>}
 </section>
}
