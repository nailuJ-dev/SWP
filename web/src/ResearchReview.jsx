import React,{useRef,useState} from 'react';
import {MAX_REVIEW_BYTES,parseReview} from './research-review.mjs';

export default function ResearchReview(){
 const [review,setReview]=useState(null), [error,setError]=useState('');
 const generation=useRef(0);
 async function load(e){
  const n=++generation.current,file=e.target.files?.[0];setReview(null);setError('');
  if(!file)return;
  try {if(file.size>MAX_REVIEW_BYTES)throw Error('Review file exceeds limit');const data=parseReview(await file.text());if(n===generation.current)setReview(data)}
  catch(err){if(n===generation.current)setError(err.message)}
 }
 return <section className="research-review" aria-labelledby="research-heading">
  <h3 id="research-heading">Evolution Fabric — research review</h3>
  <p>Read-only, local file viewer. Imported data is unverified in this browser. Verify the signed review against independently pinned policy, reviewer key and ledger head with <code>review-verify</code>. No upload or activation.</p>
  <label>Research review JSON<input type="file" accept=".json,application/json" onChange={load}/></label>
  {error&&<p role="alert">{error}</p>}
  {review&&<div aria-live="polite">
   <p><strong>Imported record (unverified)</strong> — production champion unchanged.</p>
   <dl><dt>Scope / run</dt><dd>{review.scope} / {review.run}</dd><dt>Candidate</dt><dd>{review.candidate}</dd><dt>Human research decision</dt><dd>{review.decision}</dd><dt>Reason</dt><dd>{review.reason}</dd></dl>
   <h4>Evidence links</h4><ol><li>Frozen selection <code>{review.frozen}</code></li><li>Grade <code>{review.grade}</code></li><li>Ledger #{review.sequence} <code>{review.head}</code></li><li>Review — no production transition</li></ol>
   {review.datasets.map(d=><section key={d.id}><h4>{d.id}</h4><p>Point: {d.point?'pass':'fail'} · Coverage: {d.coverage?'pass':'fail'} · Bootstrap: {d.interval?'pass':'fail'}</p><table><caption>Reported metrics (unverified)</caption><thead><tr><th scope="col">Steps</th><th scope="col">Base MAE</th><th scope="col">Candidate MAE</th><th scope="col">Coverage</th></tr></thead><tbody>{d.metrics.map(m=><tr key={m.horizon}><th scope="row">{m.horizon}</th><td>{m.baseline.toFixed(3)}</td><td>{m.candidate.toFixed(3)}</td><td>{(100*m.coverage).toFixed(1)}%</td></tr>)}</tbody></table></section>)}
  </div>}
 </section>
}
