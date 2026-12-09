package main

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

const quake = `{"type":"FeatureCollection","features":[{"type":"Feature","id":"us1","geometry":{"type":"Point","coordinates":[12,42,3]},"properties":{"time":1700000000000,"updated":1700000001000,"mag":4.2,"place":"test"}}]}`
const eonet = `{"events":[{"id":"EONET_1","title":"storm","geometry":[{"date":"2025-01-01T00:00:00Z","type":"Point","coordinates":[1,2]},{"date":"2025-01-02T00:00:00Z","type":"Polygon","coordinates":[]}]}]}`

func TestNormalizeUSGS(t *testing.T) {
	b, skipped, err := normalize("usgs", []byte(quake))
	if err != nil || skipped != 0 || len(b) != 1 {
		t.Fatalf("%v %d %v", b, skipped, err)
	}
	if b[0].ObservedAt != "2023-11-14T22:13:20Z" || b[0].Data.Features[0].ID != "us1" || b[0].Data.Features[0].Properties["depth_km"] != float64(3) {
		t.Fatalf("%+v", b)
	}
}
func TestNormalizeEONET(t *testing.T) {
	b, s, e := normalize("eonet", []byte(eonet))
	if e != nil || s != 1 || len(b) != 1 || b[0].Data.Features[0].ID != "EONET_1@2025-01-01T00:00:00Z" {
		t.Fatalf("%+v %d %v", b, s, e)
	}
}
func TestRejectInvalidAndUnknown(t *testing.T) {
	for _, raw := range []string{strings.Replace(quake, "12,42", "181,42", 1), strings.Replace(quake, `"id":"us1"`, `"id":""`, 1), quake + ` {}`} {
		if _, _, e := normalize("usgs", []byte(raw)); e == nil {
			t.Fatal("accepted invalid")
		}
	}
	if _, _, e := normalize("unknown", []byte(quake)); e == nil {
		t.Fatal("unknown feed")
	}
}
func TestNoRedirectAndNoCredentialsToProvider(t *testing.T) {
	hits := 0
	dst := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { hits++; w.Write([]byte(quake)) }))
	defer dst.Close()
	src := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "" {
			t.Error("leaked auth")
		}
		http.Redirect(w, r, dst.URL, 302)
	}))
	defer src.Close()
	_, e := fetch(context.Background(), newClient(), src.URL)
	if e == nil || hits != 0 {
		t.Fatal("redirect followed")
	}
}
func TestBoundedRead(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.Write([]byte(strings.Repeat("a", maxBytes+1))) }))
	defer srv.Close()
	if _, e := fetch(context.Background(), newClient(), srv.URL); e == nil {
		t.Fatal("oversize accepted")
	}
}
func TestPullToPushE2E(t *testing.T) {
	src := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "" {
			t.Error("leak")
		}
		io.WriteString(w, quake)
	}))
	defer src.Close()
	paths := []string{}
	dst := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		paths = append(paths, r.URL.Path)
		if r.Header.Get("Authorization") != "Bearer test-token" {
			t.Error("missing token")
		}
		body, _ := io.ReadAll(r.Body)
		if r.URL.Path == "/api/v1/ingest/geojson" && !strings.Contains(string(body), "2023-11-14T22:13:20Z") {
			t.Error("timestamp lost")
		}
		w.WriteHeader(200)
	}))
	defer dst.Close()
	ctx, cancel := context.WithTimeout(context.Background(), time.Second*5)
	defer cancel()
	raw, e := fetch(ctx, newClient(), src.URL)
	if e != nil {
		t.Fatal(e)
	}
	b, _, e := normalize("usgs", raw)
	if e != nil {
		t.Fatal(e)
	}
	if e = push(ctx, newClient(), dst.URL, "test-token", "usgs", b); e != nil {
		t.Fatal(e)
	}
	if strings.Join(paths, ",") != "/api/v1/sources,/api/v1/ingest/geojson" {
		t.Fatal(paths)
	}
}

func TestNullCoordinateRejected(t *testing.T) {
	for _, c := range []struct{ name, raw string }{
		{"usgs", `{"type":"FeatureCollection","features":[{"type":"Feature","id":"x","geometry":{"type":"Point","coordinates":[null,48,1]},"properties":{"time":1700000000000}}]}`},
		{"eonet", `{"events":[{"id":"x","geometry":[{"date":"2020-01-01T00:00:00Z","type":"Point","coordinates":[2,null]}]}]}`},
	} {
		if _, _, err := normalize(c.name, []byte(c.raw)); err == nil {
			t.Errorf("%s accepted missing coordinate as zero", c.name)
		}
	}
}
