"""Run after restarting a PostGIS-backed API with the same database."""
import json, os
from pathlib import Path
from test_http import call
r=json.loads(Path(os.environ['SWP_E2E_RECEIPT']).read_text())
status,body=call('/api/v1/decisions/'+r['decision_id']+'/replay',{})
assert status==200 and body['report']['matched'], (status,body)
status,body=call('/api/v1/time-machine/snapshots/'+r['snapshot_id']+'/replay',{})
assert status==200 and body['matched'], (status,body)
print('RESTART REPLAY OK (PostGIS)')
