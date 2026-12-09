import React,{useMemo,useState}from'react';
import{createRoot}from'react-dom/client';
import'./style.css';
import ResearchReview from './ResearchReview.jsx';
import ResearchCatalog from './ResearchCatalog.jsx';

// Same-origin only. The operator credential is kept in component memory.
const API='';
const MODEL_FIXTURE=JSON.stringify({sources:[{id:'synthetic-fixture',sha256:'a'.repeat(64)}],series:{unit:'degC',reference:[10,11,12,10,11,12,10,11],value:30}},null,2);
const FORECAST_FIXTURE=JSON.stringify({sources:[{id:'synthetic-history',sha256:'a'.repeat(64)}],forecast:{unit:'degC',start_at:'2020-01-01T00:00:00Z',step_seconds:3600,horizon_steps:2,values:Array.from({length:100},(_,i)=>10+i/10),scenario_delta:2}},null,2);
const DEFAULT_BBOX={west:-1.80,south:48.00,east:-1.50,north:48.20};

async function post(path,body,token){
 const r=await fetch(`${API}${path}`,{method:'POST',redirect:'error',cache:'no-store',headers:{'content-type':'application/json',authorization:`Bearer ${token}`},body:JSON.stringify(body)});
 const text=await r.text();let data;try{data=JSON.parse(text)}catch{data={error:text}}
 if(!r.ok)throw new Error(data?.error||data?.message||text||`HTTP ${r.status}`);return data;
}

function App(){
 const [token,setToken]=useState(''); const [catalogEpoch,setCatalogEpoch]=useState(0); const [previewKey,setPreviewKey]=useState(null);
 const now=useMemo(()=>new Date().toISOString(),[]);
 const[valid,setValid]=useState(now);const[known,setKnown]=useState(now);
 const[selected,setSelected]=useState('');
 const[replayReport,setReplayReport]=useState(null);const[snapshotId,setSnapshotId]=useState('');const[contextSnapshot,setContextSnapshot]=useState(null);const[contextReplay,setContextReplay]=useState(null);const[lookupId,setLookupId]=useState('');const[comparison,setComparison]=useState(null);
 const[command,setCommand]=useState('Montre les équipements dégradés dans cette zone depuis 6 heures avec leur historique');
 const[preview,setPreview]=useState(null);const[result,setResult]=useState(null);const[assurance,setAssurance]=useState(null);const[decisionId,setDecisionId]=useState(null);const[envelopeDigest,setEnvelopeDigest]=useState(null);const[error,setError]=useState('');
 const[modelInput,setModelInput]=useState(MODEL_FIXTURE);const[modelReceipt,setModelReceipt]=useState(null);const[modelReplay,setModelReplay]=useState(null);
 const[busy,setBusy]=useState(false);const[voiceMode,setVoiceMode]=useState(false);const[voiceConfidence,setVoiceConfidence]=useState(.95);
 const payload={text:command,selected_bbox:DEFAULT_BBOX,valid_at:valid,known_at:known,confirmed:false};
 async function compile(){setBusy(true);setError('');setResult(null);setAssurance(null);setDecisionId(null);setEnvelopeDigest(null);setReplayReport(null);try{const d=await post('/api/v1/geo/preview',payload,token);setPreview(d.preview);setPreviewKey(JSON.stringify(payload))}catch(e){setError(e.message)}finally{setBusy(false)}}
 async function execute(){setBusy(true);setError('');setReplayReport(null);setComparison(null);setContextSnapshot(null);setContextReplay(null);setSnapshotId('');try{const d=await post('/api/v1/geo/execute',{...payload,confirmed:false},token);setPreview({canonical_dsl:d.canonical_dsl,plan:d.plan});setResult(d.result);setAssurance(d.assurance);setDecisionId(d.decision_id);setEnvelopeDigest(d.envelope_digest);setSelected(d.result.features?.[0]?.entity_id||'')}catch(e){setError(e.message)}finally{setBusy(false)}}
 async function voice(){setBusy(true);setError('');try{const d=await post('/api/v1/voice/intent',{transcript:command,confidence:Number(voiceConfidence),selected_bbox:DEFAULT_BBOX,valid_at:valid,known_at:known},token);setPreviewKey(JSON.stringify(payload));setPreview({canonical_dsl:d.canonical_dsl,plan:d.plan,confirmation_required:d.voice_intent.confirmation_required});setVoiceMode(true)}catch(e){setError(e.message)}finally{setBusy(false)}}
 async function runReplay(id){setBusy(true);setError('');setReplayReport(null);try{const d=await post(`/api/v1/decisions/${encodeURIComponent(id)}/replay`,{},token);setReplayReport(d)}catch(e){setError(e.message)}finally{setBusy(false)}}
 async function compareDecisions(){setBusy(true);setError('');setComparison(null);try{const d=await post(`/api/v1/decisions/${encodeURIComponent(decisionId)}/compare`,{other_decision_id:lookupId.trim()},token);setComparison(d)}catch(e){setError(e.message)}finally{setBusy(false)}}
 async function captureContext(){setBusy(true);setError('');setContextReplay(null);setContextSnapshot(null);try{const d=await post(`/api/v1/time-machine/entities/${encodeURIComponent(selected)}/capture`,{valid_at:valid,known_at:known},token);setSnapshotId(d.snapshot_id);setContextSnapshot(d)}catch(e){setError(e.message)}finally{setBusy(false)}}
 async function replayContext(){setBusy(true);setError('');setContextReplay(null);try{const d=await post(`/api/v1/time-machine/snapshots/${encodeURIComponent(snapshotId)}/replay`,{},token);setContextReplay(d)}catch(e){setError(e.message)}finally{setBusy(false)}}
 async function runModel(){setBusy(true);setError('');setModelReceipt(null);setModelReplay(null);try{const d=await post('/api/v1/models/infer',JSON.parse(modelInput),token);setModelReceipt(d)}catch(e){setError(e.message)}finally{setBusy(false)}}
 async function replayModel(){setBusy(true);setError('');setModelReplay(null);try{const d=await post(`/api/v1/models/captures/${encodeURIComponent(modelReceipt.id)}/replay`,{},token);setModelReplay(d)}catch(e){setError(e.message)}finally{setBusy(false)}}
 const confirmation_required=Boolean(preview?.confirmation_required||preview?.plan?.confirmation_required);
 return <main>
  <header><b>Sovereign World Platform</b><span>v0.9.0-dev.5 Environmental Intelligence</span></header>
  <div className="command"><input type="password" disabled={busy} autoComplete="off" value={token} onChange={e=>{setToken(e.target.value);setCatalogEpoch(n=>n+1);setPreviewKey(null);setResult(null);setAssurance(null);setDecisionId(null);setEnvelopeDigest(null);setReplayReport(null);setSnapshotId('');setContextSnapshot(null);setContextReplay(null);setSelected('');setLookupId('');setComparison(null);setPreview(null);setModelReceipt(null);setModelReplay(null);setModelInput('{}');setError('');}} placeholder="Operator access token"/><input value={command} onChange={e=>setCommand(e.target.value)} placeholder="Ask about this area…"/><button disabled={busy} onClick={compile}>Preview</button><button disabled={busy} onClick={voice}>Voice transcript (test)</button><button className="primary" disabled={busy||!preview||previewKey!==JSON.stringify(payload)||!token||confirmation_required} onClick={execute}>Execute</button></div>
  <section className="shell"><div className="map"><span>MAP / WORLD GRAPH</span><div className="pin">{selected?`Selected: ${selected}`:"No selection"}</div>{result&&<div className="resultBadge">{result.features?.length||0} raw observation(s) — not verified</div>}</div>
  <aside><h2>Command preview</h2>{error&&<div className="error">{error}</div>}
   <section className="preview"><small>canonical_dsl</small><code>{preview?.canonical_dsl||'No command compiled yet.'}</code><div className="chips"><span>{preview?.plan?.risk||'—'}</span><span>{confirmation_required?'confirmation_required':'read-only gate'}</span></div></section>
   {voiceMode&&<section><h3>Voice</h3><label>Transcript confidence<input type="number" min="0" max="1" step="0.01" value={voiceConfidence} onChange={e=>setVoiceConfidence(e.target.value)}/></label><p>Audio transcription is supplied by the configured sovereign/local SpeechToText provider. This UI never silently enables browser/cloud ASR.</p></section>}
   <div className="cards"><section><h3>Selected asset</h3><select aria-label="Selected entity" value={selected} onChange={e=>{setSelected(e.target.value);setSnapshotId('');setContextSnapshot(null);setContextReplay(null)}}><option value="">Select observation</option>{result?.features?.map(f=><option key={f.entity_id} value={f.entity_id}>{f.entity_type} — {f.entity_id}</option>)}</select></section><section><h3>Execution plan</h3><pre>{preview?.plan?JSON.stringify(preview.plan,null,2):'Preview a command to inspect typed tools.'}</pre></section><section><h3>Assurance</h3><p><b>Decision ID</b><br/>{decisionId||'Not recorded yet.'}</p><p><b>Envelope digest</b><br/><code>{envelopeDigest||'—'}</code></p><pre>{assurance?JSON.stringify(assurance,null,2):'No assurance record yet.'}</pre></section><section><h3>Result</h3><pre>{result?JSON.stringify(result,null,2):'No execution yet.'}</pre></section></div>
   <section><h3>Time Machine — captured geo decision</h3><button disabled={busy||!token||!decisionId} onClick={()=>runReplay(decisionId)}>Replay current decision</button><label>Previous decision ID<input value={lookupId} onChange={e=>setLookupId(e.target.value)} placeholder="Decision UUID"/></label><button disabled={busy||!token||!lookupId.trim()} onClick={()=>runReplay(lookupId.trim())}>Replay by ID</button><button disabled={busy||!token||!decisionId||!lookupId.trim()} onClick={compareDecisions}>Compare current and previous</button>{comparison&&<pre>{JSON.stringify(comparison,null,2)}</pre>}<pre>{replayReport?JSON.stringify({decision_id:replayReport.decision_id,report:replayReport.report,note:replayReport.note,recorded_result:replayReport.original_result},null,2):'A replay uses captured reads, not live World State.'}</pre></section>
   <section><h3>Historical documentary context</h3><button disabled={busy||!token||!selected} onClick={captureContext}>Capture selected asset context</button><label>Snapshot ID<input value={snapshotId} onChange={e=>{setSnapshotId(e.target.value);setContextSnapshot(null);setContextReplay(null)}}/></label><button disabled={busy||!token||!snapshotId.trim()} onClick={replayContext}>Replay context</button><pre>{contextSnapshot?JSON.stringify(contextSnapshot,null,2):'No documentary context captured.'}</pre>{contextReplay&&<pre>{JSON.stringify(contextReplay,null,2)}</pre>}</section>
   <section><h3>Local environmental models</h3><p>Descriptive and experimental forecast analysis. Intervals are empirical, not calibrated; scenario offsets are not causal simulations. Samples are synthetic; source hashes are caller declarations, not verified evidence.</p><label>Model input (JSON)<textarea rows={9} value={modelInput} disabled={busy} onChange={e=>{setModelInput(e.target.value);setModelReceipt(null);setModelReplay(null)}}/></label><button disabled={busy} onClick={()=>{setModelInput(MODEL_FIXTURE);setModelReceipt(null);setModelReplay(null)}}>Load synthetic example</button><button disabled={busy} onClick={()=>{setModelInput(FORECAST_FIXTURE);setModelReceipt(null);setModelReplay(null)}}>Load forecast example</button><button disabled={busy||!token} onClick={runModel}>Run local analysis</button><button disabled={busy||!token||!modelReceipt} onClick={replayModel}>Replay capture</button>{modelReceipt&&<pre>{JSON.stringify(modelReceipt,null,2)}</pre>}{modelReplay&&<pre>{JSON.stringify(modelReplay,null,2)}</pre>}</section>
   <ResearchCatalog key={catalogEpoch} token={token}/>
   <ResearchReview/>
   <label>WORLD TIME<input value={valid} onChange={e=>setValid(e.target.value)}/></label><label>KNOWN AT<input value={known} onChange={e=>setKnown(e.target.value)}/></label>
  </aside></section>
 </main>
}
createRoot(document.getElementById('root')).render(<App/>);
