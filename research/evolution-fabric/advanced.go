package main

import (
	"context"
	"errors"
	"fmt"
	"math"
	"math/rand"
	"sort"
)

const islandCount = 4
const migrationInterval = 8
const advancedCatalogue = "SWP-CATALOGUE-3"

type Migration struct {
	At, From, To  int
	TrialID, Cell string
	Accepted      bool
}
type CellElite struct {
	Island        int
	Cell, TrialID string
}
type Counterexample struct {
	TrialID, Reason  string
	Horizon, Target  int
	Actual, Forecast float64
}

func median(v []float64) float64 { sort.Float64s(v); n := len(v); return (v[(n-1)/2] + v[n/2]) / 2 }
func robustForecast(g Genome, history []float64, h, period int) float64 {
	n := len(history)
	w := g.Window
	if w > n {
		w = n
	}
	if w < 2 {
		w = 2
	}
	v := history[n-w:]
	switch g.Kind {
	case "median":
		var scratch [window]float64
		copy(scratch[:], v)
		return median(scratch[:w])
	case "robust_drift":
		var scratch [window]float64
		delta := scratch[:w-1]
		for i := 1; i < w; i++ {
			delta[i-1] = v[i] - v[i-1]
		}
		return history[n-1] + float64(h)*median(delta)
	case "holt_winters":
		if n < 2*period {
			return history[n-1]
		}
		// Additive seasonal model; initial level and trend from two full cycles.
		a, b, c := float64(g.Alpha)/100, float64(g.Beta)/100, float64(g.Weight)/100
		l1, l2 := 0., 0.
		for i := 0; i < period; i++ {
			l1 += history[i]
			l2 += history[i+period]
		}
		l1 /= float64(period)
		l2 /= float64(period)
		trend := (l2 - l1) / float64(period)
		level := l2 + trend*float64(period-1)/2
		var scratch [52]float64
		seasonal := scratch[:period]
		for i := range seasonal {
			seasonal[i] = (history[i] - l1 - trend*(float64(i)-float64(period-1)/2) + history[i+period] - l2 - trend*(float64(i)-float64(period-1)/2)) / 2
		}
		for i := 2 * period; i < n; i++ {
			j := i % period
			old := level
			level = a*(history[i]-seasonal[j]) + (1-a)*(level+trend)
			trend = b*(level-old) + (1-b)*trend
			seasonal[j] = c*(history[i]-level) + (1-c)*seasonal[j]
		}
		return level + float64(h)*trend + seasonal[(n+h-1)%period]
	}
	return history[n-1]
}
func advancedPool() []Genome {
	p := pool()
	for _, w := range []int{4, 12, 24, 52, 104} {
		p = append(p, Genome{Kind: "median", Window: w}, Genome{Kind: "robust_drift", Window: w})
	}
	for _, a := range []int{20, 50, 80} {
		for _, b := range []int{20, 50} {
			for _, c := range []int{20, 50} {
				p = append(p, Genome{Kind: "holt_winters", Alpha: a, Beta: b, Weight: c})
			}
		}
	}
	return p
}

// Behavioral descriptors: signed bias relative to the fitting-block naive scale,
// and mean empirical coverage, not model family or syntactic complexity.
func behavior(s score, den float64) string {
	bias, cov := 0., 0.
	for _, m := range s.Metrics {
		bias += m.Bias / den / 3
		cov += m.Coverage / 3
	}
	b := 0
	switch {
	case bias < -1:
		b = 0
	case bias < -.25:
		b = 1
	case bias <= .25:
		b = 2
	case bias <= 1:
		b = 3
	default:
		b = 4
	}
	c := 0
	switch {
	case cov < .6:
		c = 0
	case cov < .8:
		c = 1
	case cov < .9:
		c = 2
	default:
		c = 3
	}
	return fmt.Sprintf("bias%d/coverage%d", b, c)
}
func distance(a, b Genome) int {
	if a.Kind != b.Kind {
		return 10000
	}
	abs := func(i int) int {
		if i < 0 {
			return -i
		}
		return i
	}
	return abs(a.Window-b.Window) + abs(a.Alpha-b.Alpha) + abs(a.Beta-b.Beta) + abs(a.Weight-b.Weight)
}
func chooseUnseen(rng *rand.Rand, pool []Genome, seen map[Genome]bool, parent Genome, other *Genome) (Genome, bool, bool) {
	available := []Genome{}
	for _, g := range pool {
		if !seen[g] {
			available = append(available, g)
		}
	}
	if len(available) == 0 {
		return Genome{}, false, false
	}
	if parent.Kind == "" || rng.Intn(4) == 0 {
		return available[rng.Intn(len(available))], false, false
	}
	target := parent
	crossed := false
	if other != nil && other.Kind == parent.Kind {
		target.Window = other.Window
		target.Beta = other.Beta
		crossed = true
	}
	best := math.MaxInt
	nearest := []Genome{}
	for _, g := range available {
		d := distance(target, g)
		if d < best {
			best = d
			nearest = nil
		}
		if d == best {
			nearest = append(nearest, g)
		}
	}
	if best >= 10000 {
		return available[rng.Intn(len(available))], false, false
	}
	return nearest[rng.Intn(len(nearest))], true, crossed
}
func advancedSearch(ctx context.Context, p PublicSlice, seed int64, budget int) (Report, error) {
	plan := DefaultPlan()
	plan.Seed = seed
	plan.Budget = budget
	a := p.dataset()
	r := Report{Version: Version, Plan: plan, Development: a.ref(), StrategyBest: map[string]float64{}, Catalogue: advancedCatalogue}
	if e := p.validate(); e != nil {
		return r, e
	}
	catalogue := advancedPool()
	if budget < 4 || budget > len(catalogue) {
		return r, errors.New("invalid advanced budget")
	}
	if e := ctx.Err(); e != nil {
		return r, e
	}
	// Deterministic upper bound in forecast-loop work units (not CPU time).
	r.WorkBound = int64(3*budget) * int64(p.Total) * 3 * window * 8
	if r.WorkBound > plan.MaxWork {
		return r, errors.New("advanced work budget exceeded")
	}
	start, end := p.Total*55/100, p.Total*3/4
	den := scale(a, p.Total)
	if den < 1e-12 {
		return r, errors.New("undefined scale")
	}
	scope := hash(canonical(struct {
		P      string
		Seed   int64
		Budget int
		C      string
	}{a.SHA, seed, budget, advancedCatalogue}))
	best := -1
	eval := func(g Genome, strategy string, island int, parent, other string) (int, error) {
		s, e := gradeLayout(ctx, a, g, start, end, p.Total)
		if e != nil {
			return 0, e
		}
		if math.IsNaN(s.Objective) || math.IsInf(s.Objective, 0) {
			return 0, errors.New("nonfinite score")
		}
		id := fmt.Sprintf("%s/%03d", scope, len(r.Trials))
		t := Trial{ID: id, Parent: parent, OtherParent: other, Strategy: strategy, Genome: g, Validation: s.Metrics, Objective: s.Objective, Disposition: "not_selected", Island: island, Cell: behavior(s, den)}
		i := len(r.Trials)
		r.Trials = append(r.Trials, t)
		if best < 0 || t.Objective < r.Trials[best].Objective {
			best = i
		}
		if v, ok := r.StrategyBest[strategy]; !ok || t.Objective < v {
			r.StrategyBest[strategy] = t.Objective
		}
		if strategy == "islands" && len(r.Counterexamples) < 16 {
			for _, m := range s.Metrics {
				if m.Coverage >= .8 {
					continue
				}
				worst := -1.
				var c Counterexample
				for j := start + m.Horizon - 1; j < end; j++ {
					f := point(g, a, j, m.Horizon)
					err := math.Abs(f - a.Values[j])
					if err > worst {
						worst = err
						c = Counterexample{id, "validation coverage below 80%; largest absolute error", m.Horizon, j, a.Values[j], f}
					}
				}
				r.Counterexamples = append(r.Counterexamples, c)
				break
			}
		}
		return i, nil
	}
	random := rand.New(rand.NewSource(seed))
	perm := random.Perm(len(catalogue))
	for i := 0; i < budget; i++ {
		if _, e := eval(catalogue[i*len(catalogue)/budget], "grid", -1, "", ""); e != nil {
			return r, e
		}
		if _, e := eval(catalogue[perm[i]], "random", -1, "", ""); e != nil {
			return r, e
		}
	}
	archives := make([]map[string]int, islandCount)
	rngs := make([]*rand.Rand, islandCount)
	for i := range archives {
		archives[i] = map[string]int{}
		rngs[i] = rand.New(rand.NewSource(seed + int64(i+1)*7919))
	}
	insert := func(island, index int) bool {
		t := r.Trials[index]
		old, ok := archives[island][t.Cell]
		if !ok || t.Objective < r.Trials[old].Objective {
			archives[island][t.Cell] = index
			return true
		}
		return false
	}
	sortedCells := func(island int) []string {
		keys := []string{}
		for k := range archives[island] {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		return keys
	}
	seen := map[Genome]bool{}
	for i := 0; i < budget; i++ {
		island := i % islandCount
		rng := rngs[island]
		keys := sortedCells(island)
		var parent, other string
		var pg Genome
		var og *Genome
		if len(keys) > 0 {
			t := r.Trials[archives[island][keys[rng.Intn(len(keys))]]]
			parent = t.ID
			pg = t.Genome
			if len(keys) > 1 && i%3 == 0 {
				u := r.Trials[archives[island][keys[rng.Intn(len(keys))]]]
				if u.ID != t.ID && u.Genome.Kind == pg.Kind {
					g := u.Genome
					og = &g
					other = u.ID
				}
			}
		}
		g, usedParent, crossed := chooseUnseen(rng, catalogue, seen, pg, og)
		if !usedParent {
			parent = ""
		}
		if !crossed {
			other = ""
		}
		seen[g] = true
		idx, e := eval(g, "islands", island, parent, other)
		if e != nil {
			return r, e
		}
		insert(island, idx)
		if (i+1)%migrationInterval == 0 && i+1 < budget { // snapshot all donors before changing any recipient
			donors := make([]int, islandCount)
			for j := range donors {
				donors[j] = -1
				for _, k := range sortedCells(j) {
					idx := archives[j][k]
					if donors[j] < 0 || r.Trials[idx].Objective < r.Trials[donors[j]].Objective {
						donors[j] = idx
					}
				}
			}
			for from, idx := range donors {
				if idx < 0 {
					continue
				}
				to := (from + 1) % islandCount
				accepted := insert(to, idx)
				r.Migrations = append(r.Migrations, Migration{i + 1, from, to, r.Trials[idx].ID, r.Trials[idx].Cell, accepted})
			}
		}
	}
	for i := range archives {
		for _, k := range sortedCells(i) {
			id := r.Trials[archives[i][k]].ID
			r.IslandArchive = append(r.IslandArchive, CellElite{i, k, id})
			r.Archive = append(r.Archive, id)
		}
	}
	r.Winner = r.Trials[best].Genome
	r.WinnerID = r.Trials[best].ID
	r.Trials[best].Disposition = "frozen_for_holdout"
	for i, t := range r.Trials {
		dominated := false
		for j, u := range r.Trials {
			if i != j && u.Objective <= t.Objective && u.Genome.complexity() <= t.Genome.complexity() && (u.Objective < t.Objective || u.Genome.complexity() < t.Genome.complexity()) {
				dominated = true
				break
			}
		}
		if !dominated {
			r.Pareto = append(r.Pareto, t.ID)
		}
	}
	return r, nil
}
