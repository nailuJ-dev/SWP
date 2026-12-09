package main

import (
	"bytes"
	"context"
	"encoding/json"
	"math"
	"strings"
	"testing"
)

func synthetic(id string, offset float64) Dataset {
	v := make([]float64, 400)
	for i := range v {
		v[i] = offset + float64(i)/10 + 3*math.Sin(float64(i%12)*math.Pi/6)
	}
	return Dataset{ID: id, Unit: "degC", Period: 12, Values: v, SHA: strings.Repeat(id, 64)}
}
func TestCausalAndSeasonal(t *testing.T) {
	v := []float64{1, 2, 3, 4, 5, 6}
	if got := predict(Genome{Kind: "seasonal"}, v, 2, 3); got != 5 {
		t.Fatal(got)
	}
	if got := predict(Genome{Kind: "persistence"}, v, 2, 3); got != 6 {
		t.Fatal(got)
	}
}
func TestDeterministicAndHoldoutIsolation(t *testing.T) {
	a, b := synthetic("a", 10), synthetic("b", 20)
	p := DefaultPlan()
	r, e := Run(context.Background(), p, a, b)
	if e != nil {
		t.Fatal(e)
	}
	r2, e := Run(context.Background(), p, a, b)
	if e != nil {
		t.Fatal(e)
	}
	x, _ := json.Marshal(r)
	y, _ := json.Marshal(r2)
	if !bytes.Equal(x, y) {
		t.Fatal("non deterministic")
	}
	for i := 300; i < len(a.Values); i++ {
		a.Values[i] += 100
	}
	for i := range b.Values {
		b.Values[i] += float64(i % 17)
	}
	r3, e := Run(context.Background(), p, a, b)
	if e != nil {
		t.Fatal(e)
	}
	if r.Winner != r3.Winner {
		t.Fatal("holdout leaked into selection")
	}
	x, _ = json.Marshal(r.Trials)
	y, _ = json.Marshal(r3.Trials)
	if !bytes.Equal(x, y) {
		t.Fatal("holdout influenced search")
	}
	if r.Status == "deployed" {
		t.Fatal("unsafe")
	}
}
func TestInvalidInputs(t *testing.T) {
	a, b := synthetic("a", 10), synthetic("b", 20)
	p := DefaultPlan()
	p.Budget = 100000
	if _, e := Run(context.Background(), p, a, b); e == nil {
		t.Fatal("unbounded")
	}
	p = DefaultPlan()
	b.SHA = a.SHA
	if _, e := Run(context.Background(), p, a, b); e == nil {
		t.Fatal("duplicate dataset")
	}
	b = synthetic("b", 20)
	b.Values[0] = math.NaN()
	if _, e := Run(context.Background(), p, a, b); e == nil {
		t.Fatal("NaN")
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, e := Run(ctx, p, a, synthetic("b", 20)); e == nil {
		t.Fatal("ignored cancellation")
	}
}

func TestAcceptanceGate(t *testing.T) {
	b := []Metric{{MAE: 10}, {MAE: 10}, {MAE: 10}}
	if !pass(b, []Metric{{MAE: 8}, {MAE: 8}, {MAE: 8}}) {
		t.Fatal("valid improvement rejected")
	}
	if pass(b, []Metric{{MAE: 1}, {MAE: 1}, {MAE: 11}}) {
		t.Fatal("regression hidden by aggregate gain")
	}
	if pass(b, b) {
		t.Fatal("no improvement accepted")
	}
}
func TestLineageAndBudget(t *testing.T) {
	p := DefaultPlan()
	r, e := Run(context.Background(), p, synthetic("a", 10), synthetic("b", 20))
	if e != nil {
		t.Fatal(e)
	}
	if len(r.Trials) != 3*p.Budget {
		t.Fatal("budget")
	}
	seen := map[string]bool{}
	for _, v := range r.Trials {
		for _, id := range []string{v.Parent, v.OtherParent} {
			if id != "" && !seen[id] {
				t.Fatal("missing parent", id)
			}
		}
		if seen[v.ID] {
			t.Fatal("duplicate trial")
		}
		seen[v.ID] = true
	}
	if !seen[r.WinnerID] || len(r.Archive) == 0 || len(r.Pareto) == 0 {
		t.Fatal("incomplete evidence")
	}
	digest := r.Digest
	r.Digest = ""
	if hash(canonical(r)) != digest {
		t.Fatal("digest mismatch")
	}
}
