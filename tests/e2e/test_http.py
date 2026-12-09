"""Black-box HTTP contract against running Rust API (CI executes memory AND PostGIS)."""
import json, os, subprocess, time, tempfile, unittest, urllib.request, urllib.error, urllib.parse
from datetime import datetime, timezone
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
READ=os.environ['SWP_READ_TOKEN']; WRITE=os.environ['SWP_INGEST_TOKEN']
BASE=os.environ.get('SWP_TEST_API','http://127.0.0.1:8080')
def call(path, body=None, token=READ, headers=None):
 h={'Content-Type':'application/json'}
 if token: h['Authorization']='Bearer '+token
 h.update(headers or {})
 try:
  with urllib.request.urlopen(urllib.request.Request(BASE+path, data=None if body is None else json.dumps(body).encode(),headers=h),timeout=10) as r: return r.status,json.loads(r.read())
 except urllib.error.HTTPError as e: return e.code,e.read().decode()
def now(): return datetime.now(timezone.utc).isoformat()
class HTTPFlow(unittest.TestCase):
 def test_full_flow(self):
  q=lambda v,k: '?'+urllib.parse.urlencode({'valid_at':v,'known_at':k})
  t=now(); self.assertEqual(call('/api/v1/world/snapshot'+q(t,t),token=None)[0],401)
  self.assertEqual(call('/api/v1/world/snapshot'+q(t,t),headers={'x-swp-tenant':'other'})[0],403)
  source={'id':'e2e-sensor','name':'fixture','kind':'sensor','classification':'internal'}
  self.assertEqual(call('/api/v1/sources',source)[0],403)
  self.assertEqual(call('/api/v1/sources',source,WRITE)[0],200)
  self.assertEqual(call('/api/v1/sources',{**source,'classification':'public'},WRITE)[0],409)
  self.assertEqual(call('/api/v1/world/snapshot'+q(t,t),token=WRITE)[0],403)
  def batch(at,status,invalid=False):
   f={'type':'Feature','id':'pump','geometry':{'type':'Point','coordinates':[1,2]},'properties':{'entity_type':'asset','status':status}}
   features=[f]+([{'type':'Feature','id':'bad','geometry':{'type':'Point','coordinates':[200,2]},'properties':{}}] if invalid else [])
   return {'source_id':'e2e-sensor','observed_at':at,'data':{'type':'FeatureCollection','features':features}}
  a='2025-01-01T00:00:00Z'; b='2025-01-02T00:00:00Z'; m='2025-01-01T12:00:00Z'
  self.assertEqual(call('/api/v1/ingest/geojson',batch(a,'bad',True),WRITE)[0],422)
  self.assertEqual(call('/api/v1/world/snapshot'+q(a,now()))[1]['entities'],[])
  code,r=call('/api/v1/ingest/geojson',batch(a,'operational'),WRITE);self.assertEqual(code,200,'fixture ingestion failed');eid=r['entity_ids'][0];k1=now();time.sleep(.02)
  self.assertEqual(call('/api/v1/ingest/geojson',batch(b,'degraded'),WRITE)[0],200)
  self.assertEqual(call('/api/v1/ingest/geojson',batch(b,'degraded'),WRITE)[0],200)
  self.assertEqual(call('/api/v1/world/entities/'+eid+q(m,now()))[1]['entity']['attributes']['status'],'operational')
  self.assertEqual(call('/api/v1/world/entities/'+eid+q(b,now()))[1]['entity']['attributes']['status'],'degraded')
  self.assertEqual(call('/api/v1/world/entities/'+eid+q(b,k1))[1]['entity']['attributes']['status'],'operational')
  req={'text':'FIND entity WHERE status = degraded INCLUDE history LIMIT 10','valid_at':b,'known_at':now(),'confirmed':False}
  code,r=call('/api/v1/geo/execute',req);self.assertEqual(code,200);self.assertEqual(r['assurance']['reproducibility'],'r2');self.assertTrue(r['assurance']['confidence']['abstain']);self.assertEqual(r['result']['features'][0]['entity_id'],eid)
  decision=r['decision_id']; replay_path='/api/v1/decisions/'+decision+'/replay'
  code,audit=call('/api/v1/decisions/'+decision);self.assertEqual(code,200);self.assertTrue(audit['replay_available']);self.assertNotIn('replay_trace',audit['decision'])
  self.assertEqual(call(replay_path,{},token=None)[0],401)
  self.assertEqual(call(replay_path,{},token=WRITE)[0],403)
  self.assertEqual(call(replay_path,{},headers={'x-swp-tenant':'other'})[0],403)
  code,replayed=call(replay_path,{});self.assertEqual(code,200);self.assertTrue(replayed['report']['matched']);self.assertEqual(replayed['report']['consumed_reads'],2);self.assertEqual(replayed['original_result'],r['result'])
  self.assertEqual(call('/api/v1/geo/execute',{**req,'known_at':'2099-01-01T00:00:00Z'})[0],400)
  # Historical knowledge cutoff and explicit context capture. Later manual is excluded.
  before=now();time.sleep(.02)
  doc={'source_id':'e2e-sensor','title':'Pump maintenance A','media_type':'text/plain','classification':'internal','text':'Pump requires filter A.','entity_ids':[eid]}
  self.assertEqual(call('/api/v1/knowledge/documents',doc,WRITE)[0],200)
  cap='/api/v1/time-machine/entities/'+eid+'/capture'
  code,old=call(cap,{'valid_at':b,'known_at':before,'q':'pump filter'});self.assertEqual(code,200);self.assertEqual(old['document_count'],0)
  known=now();code,snap=call(cap,{'valid_at':b,'known_at':known,'q':'pump filter'});self.assertEqual(code,200);self.assertEqual(snap['document_count'],1);sid=snap['snapshot_id']
  time.sleep(.02);self.assertEqual(call('/api/v1/knowledge/documents',{**doc,'title':'Pump maintenance B','text':'Pump requires filter B.'},WRITE)[0],200)
  code,newer=call(cap,{'valid_at':b,'known_at':now(),'q':'pump filter'});self.assertEqual(code,200);self.assertEqual(newer['document_count'],2)
  sp='/api/v1/time-machine/snapshots/'+sid;self.assertEqual(call(sp,token=WRITE)[0],403);self.assertEqual(call(sp,headers={'x-swp-tenant':'other'})[0],403)
  self.assertEqual(call(sp)[1]['document_count'],1);self.assertTrue(call(sp+'/replay',{})[1]['matched'])
  # Advance live world; archived query still replays the original result, comparison differs.
  c='2025-01-03T00:00:00Z';self.assertEqual(call('/api/v1/ingest/geojson',batch(c,'operational'),WRITE)[0],200)
  code,after=call('/api/v1/geo/execute',{**req,'valid_at':c,'known_at':now()});self.assertEqual(code,200);self.assertEqual(after['result']['features'],[])
  code,replayed=call(replay_path,{});self.assertEqual(code,200);self.assertTrue(replayed['report']['matched']);self.assertEqual(replayed['original_result'],r['result'])
  code,cmp=call('/api/v1/decisions/'+decision+'/compare',{'other_decision_id':after['decision_id']});self.assertEqual(code,200);self.assertFalse(cmp['equal']);self.assertTrue(cmp['differences'])
  receipt=os.environ.get('SWP_E2E_RECEIPT')
  if receipt: Path(receipt).write_text(json.dumps({'decision_id':decision,'snapshot_id':sid}))
  self.assertEqual(call('/api/v1/geo/compile',{**req,'text':'""'})[0],400)
  # Actual connector process -> actual API, offline fixture. No external network.
  with tempfile.TemporaryDirectory() as tmp:
   for name in ('usgs','eonet'):
    args=[str(ROOT/'connectors/publicfeeds/swp-feeds'),'-feed',name,'-file',str(ROOT/f'connectors/publicfeeds/fixtures/{name}.json'),'-api',BASE,'-archive-dir',str(Path(tmp)/'archive'),'-cell',os.environ['SWP_CELL_TENANT']]
    subprocess.run(args,check=True,timeout=60);subprocess.run(args,check=True,timeout=60)
  rows=call('/api/v1/world/snapshot'+q(now(),now()))[1]['entities']; self.assertTrue(any(x['entity_type']=='earthquake_observation' for x in rows))
if __name__=='__main__': unittest.main()
