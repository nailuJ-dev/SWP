"""Run against real worker or authenticated Rust API. No public network."""
import json, os, urllib.request, urllib.error, unittest
BASE=os.environ.get('SWP_MODEL_E2E_URL','http://127.0.0.1:8080/api/v1/models')
DIRECT=os.environ.get('SWP_MODEL_E2E_DIRECT')=='1'
TOKEN=os.environ['SWP_MODEL_TOKEN' if DIRECT else 'SWP_READ_TOKEN']
TENANT=os.environ['SWP_CELL_TENANT']

def call(path, body=None, token=TOKEN, tenant=TENANT):
    data=None if body is None else (body if isinstance(body,bytes) else json.dumps(body).encode())
    req=urllib.request.Request(BASE+path,data=data,headers={'Authorization':'Bearer '+token,'X-SWP-Tenant':tenant,'Content-Type':'application/json'})
    try:
        with urllib.request.urlopen(req,timeout=10) as r: return r.status,json.load(r)
    except urllib.error.HTTPError as e: return e.code,None

def replay_path(id): return ('/replay/' if DIRECT else '/captures/')+id+('' if DIRECT else '/replay')

def fixture(): return {'sources':[{'id':'synthetic-fixture','sha256':'a'*64}], 'series':{'unit':'degC','reference':[10,11,12,10,11,12,10,11],'value':30}}

class Models(unittest.TestCase):
    def test_round_trip(self):
        status,reg=call('/registry');self.assertEqual(status,200);self.assertEqual(len(reg['models']),5)
        status,r=call('/infer',fixture());self.assertEqual(status,200);self.assertEqual(r['output']['status'],'candidate_anomaly');self.assertEqual(r['output']['confidence'],'uncalibrated');self.assertNotIn('input',r)
        status,rep=call(replay_path(r['id']),{});self.assertEqual(status,200);self.assertTrue(rep['match']);self.assertEqual(rep['receipt']['sha256'],r['sha256'])
        if os.environ.get('SWP_MODEL_E2E_RECEIPT'):
            with open(os.environ['SWP_MODEL_E2E_RECEIPT'],'w') as f:json.dump(r,f)
    def test_access_and_bad_input(self):
        self.assertEqual(call('/registry',token='bad')[0],401)
        self.assertEqual(call('/registry',tenant='other-cell')[0],403)
        if not DIRECT:self.assertEqual(call('/infer',fixture(),token=os.environ['SWP_INGEST_TOKEN'])[0],403)
        f=fixture();del f['series']['value'];self.assertEqual(call('/infer',f)[0],400)
        duplicate=json.dumps(fixture()).replace('"value": 30','"value": 30, "value": 10').encode();self.assertEqual(call('/infer',duplicate)[0],400)
    def test_forecast_evaluation(self):
        data={'sources':[{'id':'synthetic-history','sha256':'a'*64}], 'forecast':{'unit':'degC','start_at':'2020-01-01T00:00:00Z','step_seconds':3600,'horizon_steps':2,'values':list(range(100)),'scenario_delta':2}}
        status,r=call('/infer',data);self.assertEqual(status,200);self.assertEqual(r['output']['metrics']['point'],101);self.assertEqual(r['output']['metrics']['scenario_point'],103)
        path=('/evaluate/'+r['id']) if DIRECT else ('/captures/'+r['id']+'/evaluate')
        obs={'target_at':'2020-01-05T05:00:00Z','unit':'degC','value':102,'source':{'id':'synthetic-observation','sha256':'b'*64}}
        status,ev=call(path,obs);self.assertEqual(status,200);self.assertEqual(ev['output']['metrics']['absolute_error'],1);self.assertEqual(ev['output']['references']['forecast_sha256'],r['sha256'])
        status,rep=call(replay_path(ev['id']),{});self.assertEqual(status,200);self.assertTrue(rep['match'])
        obs['target_at']='2020-01-05T06:00:00Z';self.assertEqual(call(path,obs)[0],400)
        if not DIRECT:self.assertEqual(call(path,obs,token=os.environ['SWP_INGEST_TOKEN'])[0],403)
    def test_restart_capture(self):
        if os.environ.get('SWP_MODEL_E2E_RESTART')!='1':self.skipTest('restart mode not requested')
        with open(os.environ['SWP_MODEL_E2E_RECEIPT']) as f:r=json.load(f)
        code,rep=call(replay_path(r['id']),{});self.assertEqual(code,200);self.assertTrue(rep['match']);self.assertEqual(rep['receipt']['sha256'],r['sha256'])
if __name__=='__main__':unittest.main()
