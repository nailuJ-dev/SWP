package main

import (
	"bytes"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

const testToken = "worker-credential-00000000000000000000000"

func fixture() Input {
	i := testInput("")
	i.Series = &Series{Unit: "degC", Reference: []float64{10, 11, 12, 10, 11, 12, 10, 11}, Value: 30}
	return i
}
func request(t *testing.T, server *httptest.Server, method, path, token, tenant string, body []byte) (int, []byte) {
	t.Helper()
	r, e := http.NewRequest(method, server.URL+path, bytes.NewReader(body))
	if e != nil {
		t.Fatal(e)
	}
	r.Header.Set("Authorization", "Bearer "+token)
	r.Header.Set("X-SWP-Tenant", tenant)
	r.Header.Set("Content-Type", "application/json")
	resp, e := server.Client().Do(r)
	if e != nil {
		t.Fatal(e)
	}
	defer resp.Body.Close()
	b, e := io.ReadAll(resp.Body)
	if e != nil {
		t.Fatal(e)
	}
	return resp.StatusCode, b
}
func newTestService(t *testing.T, dir, engine string) *Service {
	t.Helper()
	s, e := NewService(dir, "cell-test", testToken, engine, 16, 8<<20)
	if e != nil {
		t.Fatal(e)
	}
	return s
}
func TestHTTPReplayRestartAndTamper(t *testing.T) {
	dir := t.TempDir()
	if e := os.Chmod(dir, 0700); e != nil {
		t.Fatal(e)
	}
	engine := strings.Repeat("a", 64)
	s := newTestService(t, dir, engine)
	srv := httptest.NewServer(s.Handler())
	in, _ := json.Marshal(fixture())
	code, b := request(t, srv, "POST", "/infer", testToken, "cell-test", in)
	if code != 200 {
		t.Fatalf("%d %s", code, b)
	}
	var receipt Receipt
	if e := json.Unmarshal(b, &receipt); e != nil || receipt.ID == "" {
		t.Fatalf("%s %v", b, e)
	}
	if bytes.Contains(b, []byte(`"reference"`)) {
		t.Fatal("raw input exposed")
	}
	srv.Close()
	s = newTestService(t, dir, engine)
	srv = httptest.NewServer(s.Handler())
	defer srv.Close()
	code, b = request(t, srv, "POST", "/replay/"+receipt.ID, testToken, "cell-test", []byte(`{}`))
	if code != 200 || !bytes.Contains(b, []byte(`"match":true`)) {
		t.Fatalf("%d %s", code, b)
	}
	code, _ = request(t, srv, "POST", "/replay/"+receipt.ID, testToken, "other", []byte(`{}`))
	if code != 403 {
		t.Fatalf("cross tenant %d", code)
	}
	path := filepath.Join(dir, receipt.ID+".json")
	if e := os.WriteFile(path, []byte(`{}`), 0600); e != nil {
		t.Fatal(e)
	}
	code, _ = request(t, srv, "POST", "/replay/"+receipt.ID, testToken, "cell-test", []byte(`{}`))
	if code != 409 {
		t.Fatalf("corruption %d", code)
	}
}
func TestHTTPBoundaries(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	s := newTestService(t, dir, strings.Repeat("a", 64))
	srv := httptest.NewServer(s.Handler())
	defer srv.Close()
	for _, tc := range []struct {
		token, tenant, body string
		code                int
	}{{"wrong", "cell-test", "{}", 401}, {testToken, "other", "{}", 403}, {testToken, "cell-test", `{"unexpected":1}`, 400}, {testToken, "cell-test", strings.Repeat(" ", MaxBody+1), 413}, {testToken, "cell-test", `{} {}`, 400}} {
		code, b := request(t, srv, "POST", "/infer", tc.token, tc.tenant, []byte(tc.body))
		if code != tc.code {
			t.Fatalf("%d want %d %s", code, tc.code, b)
		}
	}
	code, _ := request(t, srv, "GET", "/registry", testToken, "cell-test", nil)
	if code != 200 {
		t.Fatal(code)
	}
}
func TestEngineMismatchAndQuota(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	s, e := NewService(dir, "cell-test", testToken, strings.Repeat("a", 64), 1, 8<<20)
	if e != nil {
		t.Fatal(e)
	}
	srv := httptest.NewServer(s.Handler())
	in, _ := json.Marshal(fixture())
	c, b := request(t, srv, "POST", "/infer", testToken, "cell-test", in)
	if c != 200 {
		t.Fatal(c, string(b))
	}
	var r Receipt
	json.Unmarshal(b, &r)
	c, _ = request(t, srv, "POST", "/infer", testToken, "cell-test", in)
	if c != 507 {
		t.Fatalf("quota %d", c)
	}
	srv.Close()
	s = newTestService(t, dir, strings.Repeat("b", 64))
	srv = httptest.NewServer(s.Handler())
	defer srv.Close()
	c, _ = request(t, srv, "POST", "/replay/"+r.ID, testToken, "cell-test", []byte(`{}`))
	if c != 409 {
		t.Fatalf("version mismatch %d", c)
	}
}

func TestRejectAmbiguousNumericJSON(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	s := newTestService(t, dir, strings.Repeat("a", 64))
	srv := httptest.NewServer(s.Handler())
	defer srv.Close()
	prefix := `{"sources":[{"id":"fixture","sha256":"` + strings.Repeat("a", 64) + `"}],"series":{"unit":"degC","reference":[10,11,12,10,11,12,10,11]`
	for _, body := range []string{prefix + `}}`, prefix + `,"value":null}}`, prefix + `,"value":30,"value":10}}`, strings.Replace(prefix, `[10,11`, `[null,11`, 1) + `,"value":30}}`} {
		code, b := request(t, srv, "POST", "/infer", testToken, "cell-test", []byte(body))
		if code != 400 {
			t.Fatalf("ambiguous/missing value accepted: %d %s", code, b)
		}
	}
}
