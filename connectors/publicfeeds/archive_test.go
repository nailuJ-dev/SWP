package main

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
)

func TestArchivePreservesBytesAndRejectsTamper(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "archive")
	a, err := openArchive(dir, "cell-a", "http://127.0.0.1:8080", "usgs", []byte(quake))
	if err != nil {
		t.Fatal(err)
	}
	defer a.close()
	raw, err := os.ReadFile(filepath.Join(a.path, "response.json"))
	if err != nil || string(raw) != quake {
		t.Fatal("raw bytes not preserved", err)
	}
	if err := os.WriteFile(filepath.Join(a.path, "response.json"), []byte("tamper"), 0600); err != nil {
		t.Fatal(err)
	}
	a.close()
	if _, err = openArchive(dir, "cell-a", "http://127.0.0.1:8080", "usgs", []byte(quake)); err == nil {
		t.Fatal("corruption accepted")
	}
}

func TestCheckpointResumeAndCellIsolation(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "archive")
	raw := []byte(quake)
	a, err := openArchive(dir, "cell-a", "https://customer.example", "usgs", raw)
	if err != nil {
		t.Fatal(err)
	}
	batches, _, err := normalize("usgs", raw)
	if err != nil {
		t.Fatal(err)
	}
	calls := 0
	send := func(b Batch) error { calls++; return errors.New("failed") }
	if err = a.deliver(batches, send); err == nil {
		t.Fatal("failure hidden")
	}
	if calls != 1 {
		t.Fatal(calls)
	}
	a.close()
	a, err = openArchive(dir, "cell-a", "https://customer.example", "usgs", raw)
	if err != nil {
		t.Fatal(err)
	}
	if err = a.deliver(batches, func(b Batch) error { calls++; return nil }); err != nil {
		t.Fatal(err)
	}
	if err = a.deliver(batches, func(b Batch) error { t.Fatal("duplicate send"); return nil }); err != nil {
		t.Fatal(err)
	}
	a.close()
	b, err := openArchive(dir, "cell-b", "https://customer.example", "usgs", raw)
	if err != nil {
		t.Fatal(err)
	}
	defer b.close()
	if err = b.deliver(batches, func(b Batch) error { calls++; return nil }); err != nil {
		t.Fatal(err)
	}
	if calls != 3 {
		t.Fatal(calls)
	}
}

func TestArchivedHTTPDeliveryRetriesOnlyUnacknowledged(t *testing.T) {
	raw := []byte(quake)
	batches, _, _ := normalize("usgs", raw)
	requests := 0
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/api/v1/sources" {
			w.WriteHeader(200)
			return
		}
		requests++
		if requests == 1 {
			w.WriteHeader(503)
			return
		}
		w.WriteHeader(200)
	}))
	defer srv.Close()
	a, err := openArchive(filepath.Join(t.TempDir(), "archive"), "cell-a", srv.URL, "usgs", raw)
	if err != nil {
		t.Fatal(err)
	}
	defer a.close()
	for i := 0; i < 3; i++ {
		err = pushArchived(context.Background(), newClient(), srv.URL, "test-token", "usgs", batches, a)
		if (i == 0) != (err != nil) {
			t.Fatalf("iteration %d: %v", i, err)
		}
	}
	if requests != 2 {
		t.Fatalf("sent %d batches", requests)
	}
}

func TestArchiveRejectsInvalidCaptureReceipt(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "archive")
	a, err := openArchive(dir, "cell-a", "https://customer.example", "usgs", []byte(quake))
	if err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(a.path, "capture.json")
	a.close()
	if err = os.WriteFile(path, []byte(`{"sha256":"bad"}`), 0600); err != nil {
		t.Fatal(err)
	}
	if a, err = openArchive(dir, "cell-a", "https://customer.example", "usgs", []byte(quake)); err == nil {
		a.close()
		t.Fatal("accepted corrupted receipt")
	}
}
func TestCheckpointRetainsAcknowledgedFirstBatch(t *testing.T) {
	raw := []byte(quake)
	a, err := openArchive(filepath.Join(t.TempDir(), "archive"), "cell-a", "https://customer.example", "usgs", raw)
	if err != nil {
		t.Fatal(err)
	}
	defer a.close()
	b, _, err := normalize("usgs", raw)
	if err != nil {
		t.Fatal(err)
	}
	next := b[0]
	next.ObservedAt = "2025-01-01T00:00:00Z"
	b = append(b, next)
	n := 0
	err = a.deliver(b, func(Batch) error {
		n++
		if n == 2 {
			return errors.New("second batch failed")
		}
		return nil
	})
	if err == nil || n != 2 {
		t.Fatal(err, n)
	}
	err = a.deliver(b, func(batch Batch) error {
		n++
		if batch.ObservedAt != next.ObservedAt {
			t.Fatal("already acknowledged batch sent")
		}
		return nil
	})
	if err != nil || n != 3 {
		t.Fatal(err, n)
	}
}
