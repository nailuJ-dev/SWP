package main

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
)

func sampleCatalogReview() ResearchReview {
	r := ResearchReview{Schema: reviewSchema, Scope: "cell-a", PolicySHA: hash([]byte("policy")), Head: hash([]byte("head")), Sequence: 1, RunID: "run-a", GradeSHA: hash([]byte("grade")), FrozenSHA: hash([]byte("frozen")), Reviewer: hash([]byte("reviewer")), Decision: "request_research", Reason: "new dataset", State: "champion_retained", Candidate: Genome{Kind: "persistence"}, Signature: strings.Repeat("a", 128)}
	for i := 0; i < 3; i++ {
		d := DatasetEvidence{Dataset: DatasetRef{ID: fmt.Sprintf("d%d", i), SHA: hash([]byte(fmt.Sprint(i)))}}
		for _, h := range horizons {
			d.Horizons = append(d.Horizons, HorizonEvidence{Baseline: Metric{Horizon: h}, Candidate: Metric{Horizon: h}})
		}
		r.Datasets = append(r.Datasets, d)
	}
	return r
}
func TestCatalogTenantAndConflict(t *testing.T) {
	r := sampleCatalogReview()
	c := newCatalog("cell-a")
	if _, err := appendCatalog(c, "cell-b", r); err == nil {
		t.Fatal("cross-tenant import")
	}
	c, err := appendCatalog(c, "cell-a", r)
	if err != nil {
		t.Fatal(err)
	}
	again, err := appendCatalog(c, "cell-a", r)
	if err != nil || len(again.Reviews) != 1 {
		t.Fatal("identical retry not idempotent", err)
	}
	r.Reason = "changed"
	if _, err = appendCatalog(c, "cell-a", r); err == nil {
		t.Fatal("conflicting review accepted")
	}
	if len(c.Models) != 1 || c.Models[0].State != "research_only" || len(c.Edges) < 3 {
		t.Fatal("missing research graph")
	}
	if c.Models[0].FrozenSHA != c.Reviews[0].FrozenSHA {
		t.Fatal("model reference mismatch")
	}
}
func TestCatalogProjectionTampering(t *testing.T) {
	c, e := appendCatalog(newCatalog("cell-a"), "cell-a", sampleCatalogReview())
	if e != nil {
		t.Fatal(e)
	}
	raw, _ := json.MarshalIndent(c, "", "  ")
	if _, e = parseCatalog(raw, hash(raw), "cell-a"); e != nil {
		t.Fatal(e)
	}
	if _, e = parseCatalog(raw, hash([]byte("wrong")), "cell-a"); e == nil {
		t.Fatal("wrong pin")
	}
	if _, e = parseCatalog(raw, hash(raw), "cell-b"); e == nil {
		t.Fatal("wrong tenant")
	}
	c.Models[0].State = "active"
	raw, _ = json.MarshalIndent(c, "", "  ")
	if _, e = parseCatalog(raw, hash(raw), "cell-a"); e == nil {
		t.Fatal("altered model projection")
	}
}

func TestCatalogueAtomicNoOverwrite(t *testing.T) {
	path := filepath.Join(t.TempDir(), "catalog.json")
	var wg sync.WaitGroup
	successes := make(chan string, 2)
	for _, v := range []string{"one", "two"} {
		wg.Add(1)
		go func(v string) {
			defer wg.Done()
			if writeCatalog(path, []byte(v)) == nil {
				successes <- v
			}
		}(v)
	}
	wg.Wait()
	close(successes)
	if len(successes) != 1 {
		t.Fatal("expected exactly one publisher")
	}
	want := <-successes
	got, e := os.ReadFile(path)
	if e != nil || string(got) != want {
		t.Fatal("partial or wrong output", e)
	}
	if writeCatalog(path, []byte("replacement")) == nil {
		t.Fatal("overwrote immutable snapshot")
	}
}
func TestCatalogueCapacityAndDeterminism(t *testing.T) {
	c := newCatalog("cell-a")
	r := sampleCatalogReview()
	for i := 1; i <= maxCatalogReviews; i++ {
		r.Sequence = uint64(i)
		r.RunID = fmt.Sprintf("run-%d", i)
		var e error
		c, e = appendCatalog(c, "cell-a", r)
		if e != nil {
			t.Fatal(e)
		}
	}
	r.Sequence = 65
	r.RunID = "overflow"
	if _, e := appendCatalog(c, "cell-a", r); e == nil {
		t.Fatal("capacity bypass")
	}
	a, _ := json.MarshalIndent(c, "", "  ")
	b, e := projectCatalog(c.Scope, c.PreviousSHA, c.Reviews)
	if e != nil {
		t.Fatal(e)
	}
	bb, _ := json.MarshalIndent(b, "", "  ")
	if string(a) != string(bb) {
		t.Fatal("nondeterministic projection")
	}
}
