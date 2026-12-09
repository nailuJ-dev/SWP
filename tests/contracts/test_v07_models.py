from pathlib import Path
import unittest
ROOT=Path(__file__).resolve().parents[2]
class ModelContracts(unittest.TestCase):
 def read(self,p):return (ROOT/p).read_text()
 def test_gateway_default_disabled_and_fixed_address(self):
  s=self.read('services/api/src/models.rs');self.assertIn('"false".into()',s);self.assertIn('http://127.0.0.1:8091',s);self.assertIn('.no_proxy()',s);self.assertIn('Policy::none()',s)
 def test_worker_no_outbound_transport_or_dynamic_loading(self):
  s=''.join(self.read('services/environment-models/'+p) for p in ['main.go','models.go','service.go']);self.assertIn('127.0.0.1:8091',s)
  for x in ['http.Get(', 'http.Post(', 'http.Client{', 'os/exec','plugin.Open','net.Dial']:self.assertNotIn(x,s)
 def test_api_routes_and_operator_boundary(self):
  a=self.read('services/api/src/auth.rs');m=self.read('services/api/src/main.rs');self.assertIn('path == "/api/v1/models/infer"',a);self.assertIn('is_read && read',a);self.assertIn('/api/v1/models/captures/{id}/replay',m)
 def test_capture_before_success(self):
  s=self.read('services/environment-models/service.go');self.assertLess(s.index('s.store(i, o)'),s.index('respond(w, 200, receipt)'));self.assertIn('os.Link(',s);self.assertIn('r.Engine != s.engine',s)
 def test_ci_process_and_gateway(self):
  s=self.read('.github/workflows/ci.yml');self.assertIn('run_model_worker.sh',s);self.assertIn('Authenticated Rust model gateway E2E',s)
if __name__=='__main__':unittest.main()
