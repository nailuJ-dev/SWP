package main

import (
	"encoding/json"
	"net/http/httptest"
	"os"
	"strings"
	"sync"
	"testing"
)

func TestPhysicalBounds(t *testing.T) {
	for _, c := range []struct {
		unit  string
		value float64
	}{{"percent", 101}, {"K", -1}, {"degC", -274}, {"Pa", -1}, {"ug/m3", -1}} {
		in := fixture()
		in.Series.Unit = c.unit
		in.Series.Value = c.value
		if _, err := Infer(in); err == nil {
			t.Errorf("accepted invalid %s value %g", c.unit, c.value)
		}
	}
}
func TestInvalidUTF8(t *testing.T) {
	dir := t.TempDir()
	if err := os.Chmod(dir, 0700); err != nil {
		t.Fatal(err)
	}
	s := newTestService(t, dir, strings.Repeat("a", 64))
	srv := httptest.NewServer(s.Handler())
	defer srv.Close()
	// Invalid UTF-8 would otherwise be replaced by U+FFFD even in an unused JSON key/value.
	b := []byte(`{"series":{"unit":"degC","reference":[10,11,12,10,11,12,10,11],"value":30},"sources":[{"id":"fixture","sha256":"` + strings.Repeat("a", 64) + `"}],"model":""}`)
	// The invalid byte occurs in whitespace: it must be rejected, not normalized.
	b = append([]byte{0xff}, b...)
	c, _ := request(t, srv, "POST", "/infer", testToken, "cell-test", b)
	if c != 400 {
		t.Fatal(c)
	}
}
func TestDuplicateHeadersRejected(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	s := newTestService(t, dir, strings.Repeat("a", 64))
	r := httptest.NewRequest("GET", "/registry", nil)
	r.Header.Add("Authorization", "Bearer "+testToken)
	r.Header.Add("Authorization", "Bearer other")
	r.Header.Set("X-SWP-Tenant", "cell-test")
	w := httptest.NewRecorder()
	s.Handler().ServeHTTP(w, r)
	if w.Code != 401 {
		t.Fatalf("ambiguous authorization accepted: %d", w.Code)
	}
}
func TestArchiveQuotaAcrossServices(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	a, e := NewService(dir, "cell-test", testToken, strings.Repeat("a", 64), 1, 8<<20)
	if e != nil {
		t.Fatal(e)
	}
	b, e := NewService(dir, "cell-test", testToken, strings.Repeat("a", 64), 1, 8<<20)
	if e != nil {
		t.Fatal(e)
	}
	in := fixture()
	out, e := Infer(in)
	if e != nil {
		t.Fatal(e)
	}
	var wg sync.WaitGroup
	results := make(chan error, 2)
	start := make(chan struct{})
	for _, s := range []*Service{a, b} {
		wg.Add(1)
		go func(s *Service) { defer wg.Done(); <-start; _, e := s.store(in, out); results <- e }(s)
	}
	close(start)
	wg.Wait()
	close(results)
	ok := 0
	for e := range results {
		if e == nil {
			ok++
		} else if e != errQuota {
			t.Fatal(e)
		}
	}
	if ok != 1 {
		t.Fatalf("quota race: %d accepted", ok)
	}
}
func TestArchiveScopeMismatch(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	a := newTestService(t, dir, strings.Repeat("a", 64))
	in := fixture()
	o, _ := Infer(in)
	r, e := a.store(in, o)
	if e != nil {
		t.Fatal(e)
	}
	b, e := NewService(dir, "other", testToken, strings.Repeat("a", 64), 16, 8<<20)
	if e != nil {
		return
	}
	if _, _, e = b.replay(r.ID); e == nil {
		t.Fatal("cross tenant replay")
	}
}
func TestRejectMalformedCaptureJSON(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	s := newTestService(t, dir, strings.Repeat("a", 64))
	in := fixture()
	o, _ := Infer(in)
	r, e := s.store(in, o)
	if e != nil {
		t.Fatal(e)
	}
	path := dir + "/" + r.ID + ".json"
	b, _ := os.ReadFile(path)
	var v Sealed
	json.Unmarshal(b, &v)
	// Outer duplicate fields must be rejected even if their last value is identical.
	b = append([]byte(`{"sha256":"`+v.SHA256+`",`), b[1:]...)
	os.WriteFile(path, b, 0600)
	if _, _, e = s.replay(r.ID); e == nil {
		t.Fatal("duplicate seal accepted")
	}
}
