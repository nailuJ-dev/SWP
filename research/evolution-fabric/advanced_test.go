package main

import (
	"context"
	"math"
	"reflect"
	"testing"
)

func TestAdvancedModels(t *testing.T) {
	h := []float64{10, 12, 8, 10, 12, 8, 10, 12, 8, 10, 12, 8}
	for i := 1; i <= 12; i++ {
		if p := predict(Genome{Kind: "holt_winters", Alpha: 50, Beta: 20, Weight: 50}, h, i, 3); math.Abs(p-h[(i-1)%3]) > 1e-9 {
			t.Fatal(i, p)
		}
	}
	if p := predict(Genome{Kind: "median", Window: 4}, []float64{10, 10, 10, 1000}, 1, 2); p != 10 {
		t.Fatal(p)
	}
	if p := predict(Genome{Kind: "robust_drift", Window: 4}, []float64{1, 2, 3, 4, 5, 6}, 2, 2); p != 8 {
		t.Fatal(p)
	}
}
func TestAdvancedIslands(t *testing.T) {
	d := synthetic("a", 10)
	p := publicInput(d)
	plan := DefaultPlan()
	a, e := advancedSearch(context.Background(), p, plan.Seed, plan.Budget)
	if e != nil {
		t.Fatal(e)
	}
	b, e := advancedSearch(context.Background(), p, plan.Seed, plan.Budget)
	if e != nil || !reflect.DeepEqual(a, b) {
		t.Fatal("non deterministic", e)
	}
	seen := map[string]Trial{}
	unique := map[string]map[Genome]bool{}
	islands := map[int]bool{}
	for _, tr := range a.Trials {
		if unique[tr.Strategy] == nil {
			unique[tr.Strategy] = map[Genome]bool{}
		}
		if unique[tr.Strategy][tr.Genome] {
			t.Fatal("duplicate evaluation")
		}
		unique[tr.Strategy][tr.Genome] = true
		for _, id := range []string{tr.Parent, tr.OtherParent} {
			if id != "" {
				if _, ok := seen[id]; !ok {
					t.Fatal("orphan parent", id)
				}
			}
		}
		if _, ok := seen[tr.ID]; ok {
			t.Fatal("duplicate ID")
		}
		seen[tr.ID] = tr
		if tr.Strategy == "islands" {
			islands[tr.Island] = true
			if tr.Cell == "" {
				t.Fatal("missing descriptor")
			}
		}
	}
	if len(islands) != 4 || len(a.Migrations) == 0 || len(a.IslandArchive) == 0 {
		t.Fatal("missing migration or archive")
	}
	for _, m := range a.Migrations {
		if m.From == m.To || seen[m.TrialID].ID == "" {
			t.Fatal("bad migration")
		}
	}
	for _, u := range unique {
		if len(u) != plan.Budget {
			t.Fatal("unfair budget")
		}
	}
	if len(a.Trials) != 3*plan.Budget {
		t.Fatal("budget")
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, e := advancedSearch(ctx, p, 42, 32); e == nil {
		t.Fatal("cancellation ignored")
	}
}
func TestAdvancedCatalogue(t *testing.T) {
	seen := map[Genome]bool{}
	for _, g := range advancedPool() {
		if seen[g] {
			t.Fatal("duplicate", g)
		}
		seen[g] = true
	}
	if len(seen) <= len(pool()) {
		t.Fatal("catalogue not extended")
	}
}

func TestRehashedForgery(t *testing.T) {
	p := publicInput(synthetic("a", 10))
	f, e := freeze(context.Background(), p)
	if e != nil {
		t.Fatal(e)
	}
	f.Searches[0].Trials[0].Disposition = "fabricated"
	f.Digest = ""
	f.Digest = hash(canonical(f))
	if e := validateFrozen(f, p); e == nil {
		t.Fatal("rehashed forged evidence accepted")
	}
}
func TestBehaviorAndCounterexamples(t *testing.T) {
	s := score{Metrics: []Metric{{Bias: -4, Coverage: .5}, {Bias: -4, Coverage: .5}, {Bias: -4, Coverage: .5}}}
	if behavior(s, 1) != "bias0/coverage0" {
		t.Fatal(behavior(s, 1))
	}
	for i := range s.Metrics {
		s.Metrics[i].Bias = 0
		s.Metrics[i].Coverage = .95
	}
	if behavior(s, 1) != "bias2/coverage3" {
		t.Fatal(behavior(s, 1))
	}
	d := synthetic("a", 10)
	p := publicInput(d)
	r, e := advancedSearch(context.Background(), p, 42, 32)
	if e != nil {
		t.Fatal(e)
	}
	for _, c := range r.Counterexamples {
		if c.Target >= len(p.Values) || c.Target < p.Total*55/100+c.Horizon-1 || c.Actual != p.Values[c.Target] {
			t.Fatal("invalid counterexample", c)
		}
		for _, tr := range r.Trials {
			if tr.ID == c.TrialID && c.Forecast != point(tr.Genome, p.dataset(), c.Target, c.Horizon) {
				t.Fatal("nonreproducible counterexample")
			}
		}
	}
}
func BenchmarkCatalogueFamilies(b *testing.B) {
	d := synthetic("a", 10)
	p := publicInput(d)
	for _, g := range []Genome{{Kind: "persistence"}, {Kind: "seasonal"}, {Kind: "ar1", Window: 104}, {Kind: "median", Window: 104}, {Kind: "robust_drift", Window: 104}, {Kind: "holt_winters", Alpha: 50, Beta: 20, Weight: 50}} {
		b.Run(g.Kind, func(b *testing.B) {
			a := p.dataset()
			b.ReportAllocs()
			b.ResetTimer()
			for i := 0; i < b.N; i++ {
				if _, e := gradeLayout(context.Background(), a, g, p.Total*55/100, p.Total*3/4, p.Total); e != nil {
					b.Fatal(e)
				}
			}
		})
	}
}
func BenchmarkAdvancedSearch(b *testing.B) {
	p := publicInput(synthetic("a", 10))
	b.ReportAllocs()
	b.ResetTimer()
	for i := 0; i < b.N; i++ {
		if _, e := advancedSearch(context.Background(), p, 42, 32); e != nil {
			b.Fatal(e)
		}
	}
}

func TestForecastAllocationsAndInputIntegrity(t *testing.T) {
	h := synthetic("a", 10).Values[:156]
	original := append([]float64(nil), h...)
	for _, g := range []Genome{{Kind: "median", Window: 104}, {Kind: "robust_drift", Window: 104}, {Kind: "holt_winters", Alpha: 20, Beta: 20, Weight: 20}} {
		if n := testing.AllocsPerRun(100, func() { _ = predict(g, h, 4, 12) }); n != 0 {
			t.Errorf("%s: %v allocations", g.Kind, n)
		}
	}
	if !reflect.DeepEqual(h, original) {
		t.Fatal("forecast mutated history")
	}
}
