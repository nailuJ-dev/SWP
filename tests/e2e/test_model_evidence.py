"""Real API/worker/PostGIS evidence link regression. No synthetic HTTP server."""
import json
import os
import unittest
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import urlencode
from test_http import call, READ, WRITE
from test_models import fixture

def now():
    return datetime.now(timezone.utc).isoformat()

class ModelEvidence(unittest.TestCase):
    def test_graph(self):
        artifact = Path(os.environ["SWP_EVIDENCE_FIXTURE"])
        if os.environ.get("SWP_EVIDENCE_RESTART") == "1":
            saved = json.loads(artifact.read_text())
            code, data = call(saved["url"] + "?" + urlencode({"known_at": now()}))
            self.assertEqual(code, 200)
            self.assertEqual(data["links"], saved["links"])
            code, snapshot = call(saved["snapshot"])
            self.assertEqual(code,200)
            self.assertEqual(snapshot["model_evidence_count"],2)
            self.assertEqual(snapshot["digest"],saved["snapshot_digest"])
            self.assertEqual(snapshot["context"],saved["context"])
            self.assertTrue(call(saved["snapshot"]+"/replay",{})[1]["matched"])
            code, decision=call(saved["decision"]+"/replay",{})
            self.assertEqual(code,200)
            self.assertTrue(decision["report"]["matched"])
            self.assertTrue(decision["context_attachment_verified"])
            self.assertEqual(decision["original_envelope_digest"],saved["decision_digest"])
            return
        source = {"id":"model-evidence-fixture","name":"civil water gauge","kind":"sensor","classification":"internal"}
        self.assertEqual(call("/api/v1/sources", source, WRITE)[0], 200)
        at = "2025-01-01T00:00:00Z"
        batch = {"source_id":source["id"],"observed_at":at,"data":{"type":"FeatureCollection","features":[
            {"type":"Feature","id":"gauge","geometry":{"type":"Point","coordinates":[1,2]},
             "properties":{"entity_type":"water_gauge","value":12}}]}}
        code, result = call("/api/v1/ingest/geojson",batch,WRITE)
        self.assertEqual(code,200)
        entity = result["entity_ids"][0]
        known = now()
        path = "/api/v1/world/entities/" + entity
        query = "?" + urlencode({"valid_at":at,"known_at":known})
        code, before = call(path + query)
        self.assertEqual(code,200)
        revision = before["entity"]["revision_id"]
        code, receipt = call("/api/v1/models/infer",fixture())
        self.assertEqual(code,200)
        link = "/api/v1/models/captures/" + receipt["id"] + "/evidence"
        body = {"entity_id":entity,"revision_id":revision,"valid_at":at,"known_at":known,"capture_sha256":receipt["sha256"]}
        self.assertEqual(call(link,body,WRITE)[0],403)
        self.assertEqual(call(link,body,headers={"x-swp-tenant":"other-evidence-cell"})[0],403)
        self.assertEqual(call(link,{**body,"capture_sha256":"0"*64})[0],409)
        self.assertEqual(call(link,{**body,"revision_id":"00000000-0000-0000-0000-000000000001"})[0],404)
        self.assertEqual(call(link,{**body,"known_at":"2099-01-01T00:00:00Z"})[0],400)
        code, linked = call(link,body)
        self.assertEqual(code,200)
        self.assertTrue(linked["inserted"])
        self.assertEqual(linked["epistemic_status"],"estimated")
        code, retry = call(link,body)
        self.assertEqual(code,200)
        self.assertFalse(retry["inserted"])
        self.assertEqual(call(link,{**body,"valid_at":"2025-01-01T00:00:01Z"})[0],409)
        forecast = {"sources":[{"id":"synthetic-history","sha256":"a"*64}],"forecast":{"unit":"degC","start_at":"2020-01-01T00:00:00Z","step_seconds":3600,"horizon_steps":2,"values":list(range(100))}}
        code, r = call("/api/v1/models/infer",forecast)
        self.assertEqual(code,200)
        code, linked = call("/api/v1/models/captures/"+r["id"]+"/evidence",{**body,"capture_sha256":r["sha256"]})
        self.assertEqual(code,200)
        self.assertEqual(linked["epistemic_status"],"predicted")
        url=path+"/model-evidence"
        self.assertEqual(call(url+"?"+urlencode({"known_at":known}))[1]["links"],[])
        current=url+"?"+urlencode({"known_at":now()})
        self.assertEqual(call(current,token=WRITE)[0],403)
        self.assertEqual(call(current,headers={"x-swp-tenant":"other-evidence-cell"})[0],403)
        code,data=call(current)
        self.assertEqual(code,200)
        self.assertEqual({x["epistemic_status"] for x in data["links"]},{"estimated","predicted"})
        self.assertTrue(all(x["revision_id"]==revision and x["source_claims_verified"] is False for x in data["links"]))
        self.assertFalse(data["production_activation_authorized"])
        self.assertEqual(call(path+query)[1],before)
        context_url="/api/v1/context/entities/"+entity
        old=call(context_url+query)
        self.assertEqual(old[0],200)
        self.assertNotIn("model_evidence",old[1]["context"])
        current_known=now()
        context_query="?"+urlencode({"valid_at":at,"known_at":current_known})
        code,context=call(context_url+context_query)
        self.assertEqual(code,200)
        evidence=context["context"]["model_evidence"]
        self.assertEqual(len(evidence),2)
        self.assertTrue(all(e["support"]=="context" and not e["source_claims_verified"] and not e["production_activation_authorized"] for e in evidence))
        self.assertEqual(context["context"]["facts"],old[1]["context"]["facts"])
        capture_url="/api/v1/time-machine/entities/"+entity+"/capture"
        code,snapshot=call(capture_url,{"valid_at":at,"known_at":current_known})
        self.assertEqual(code,200)
        self.assertEqual(snapshot["model_evidence_count"],2)
        self.assertEqual(snapshot["context"],context["context"])
        snapshot_url="/api/v1/time-machine/snapshots/"+snapshot["snapshot_id"]
        self.assertEqual(call(snapshot_url,token=WRITE)[0],403)
        self.assertEqual(call(snapshot_url,headers={"x-swp-tenant":"other-evidence-cell"})[0],403)
        self.assertTrue(call(snapshot_url+"/replay",{})[1]["matched"])
        req={"text":"FIND entity WHERE entity_type = water_gauge LIMIT 10","valid_at":at,"known_at":current_known,"confirmed":False,
             "context_snapshot":{"snapshot_id":snapshot["snapshot_id"],"digest":snapshot["digest"]}}
        self.assertEqual(call("/api/v1/geo/execute",{**req,"context_snapshot":{**req["context_snapshot"],"digest":"0"*64}})[0],409)
        self.assertEqual(call("/api/v1/geo/execute",{**req,"known_at":known})[0],409)
        code,decision=call("/api/v1/geo/execute",req)
        self.assertEqual(code,200)
        self.assertTrue(decision["assurance"]["confidence"]["abstain"])
        decision_url="/api/v1/decisions/"+decision["decision_id"]
        code,audit=call(decision_url)
        self.assertEqual(code,200)
        refs=[e for e in audit["decision"]["evidence"] if e["kind"]=="sealed_context_snapshot"]
        self.assertEqual(len(refs),1)
        self.assertEqual(refs[0]["support"],"context")
        self.assertEqual(refs[0]["confidence"],0)
        self.assertTrue(all(refs[0]["evidence_id"] not in c["evidence_ids"] for c in audit["decision"]["claims"]))
        code,replay=call(decision_url+"/replay",{})
        self.assertEqual(code,200)
        self.assertTrue(replay["report"]["matched"])
        self.assertTrue(replay["context_attachment_verified"])
        # A bounded local concurrent workload, not a production capacity claim.
        from concurrent.futures import ThreadPoolExecutor
        from time import perf_counter
        def read_once(i):
            start=perf_counter()
            if i%2:
                status,body=call(snapshot_url)
                self.assertEqual(status,200)
                self.assertEqual(body["digest"],snapshot["digest"])
            else:
                status,body=call(decision_url+"/replay",{})
                self.assertEqual(status,200)
                self.assertTrue(body["report"]["matched"] and body["context_attachment_verified"])
            return (perf_counter()-start)*1000
        start=perf_counter()
        with ThreadPoolExecutor(max_workers=4) as executor:
            times=sorted(executor.map(read_once,range(40)))
        elapsed=perf_counter()-start
        print("MODEL_CONTEXT_LOAD "+json.dumps({"requests":40,"concurrency":4,"successes":len(times),"p50_ms":round((times[19]+times[20])/2,3),"p95_ms":round(times[37],3),"max_ms":round(times[-1],3),"requests_per_second":round(40/elapsed,3)}),flush=True)
        artifact.write_text(json.dumps({"url":url,"links":data["links"],"snapshot":snapshot_url,"context":snapshot["context"],"snapshot_digest":snapshot["digest"],"decision":decision_url,"decision_digest":decision["envelope_digest"],"engine_pin":os.environ["SWP_MODEL_EVIDENCE_ENGINE_SHA256"]}))
if __name__=="__main__":
    unittest.main()
