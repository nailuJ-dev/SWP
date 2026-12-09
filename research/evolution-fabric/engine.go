package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"math/rand"
	"sort"
)

const Version = "0.9.0-dev.5"
const maxSamples = 4096
const window = 156

var horizons = []int{1, 4, 12}

type Dataset struct {
	ID, Unit    string
	Period      int
	Values      []float64
	SHA         string
	First, Last string
}
type DatasetRef struct {
	ID, Unit, SHA, First, Last string
	Period, Count              int
}

func (d Dataset) ref() DatasetRef {
	return DatasetRef{d.ID, d.Unit, d.SHA, d.First, d.Last, d.Period, len(d.Values)}
}
func hash(b []byte) string { h := sha256.Sum256(b); return hex.EncodeToString(h[:]) }
func canonical(v any) []byte {
	b, e := json.Marshal(v)
	if e != nil {
		panic("internal non-serializable evidence")
	}
	return b
}
func valid(d Dataset) bool {
	if len(d.Values) < 300 || len(d.Values) > maxSamples || d.Period < 2 || d.Period > 52 || d.ID == "" || len(d.ID) > 100 || len(d.SHA) != 64 || (d.Unit != "ppm" && d.Unit != "degC" && d.Unit != "sunspots") {
		return false
	}
	if _, e := hex.DecodeString(d.SHA); e != nil {
		return false
	}
	for _, x := range d.Values {
		if math.IsNaN(x) || math.IsInf(x, 0) || math.Abs(x) > 1e6 || (d.Unit != "degC" && x < 0) || (d.Unit == "degC" && x < -273.15) {
			return false
		}
	}
	return true
}

type Plan struct {
	Seed              int64
	Budget            int
	Objective, Policy string
	MaxWork           int64
}

func DefaultPlan() Plan {
	return Plan{42, 32, "mean validation MASE over fixed horizons 1,4,12", "minimum 2% aggregate MAE-relative gain on both holdouts; no horizon >5% regression; human review only", 1000000000}
}

type Genome struct {
	Kind                        string
	Window, Alpha, Beta, Weight int
}

func (g Genome) complexity() int {
	switch g.Kind {
	case "persistence", "seasonal":
		return 1
	case "mean", "ses", "drift", "median":
		return 2
	default:
		return 3
	}
}
func predict(g Genome, history []float64, h, period int) float64 {
	n := len(history)
	last := history[n-1]
	w := g.Window
	if w > n {
		w = n
	}
	if w < 2 {
		w = 2
	}
	a := float64(g.Alpha) / 100
	b := float64(g.Beta) / 100
	switch g.Kind {
	case "median", "robust_drift", "holt_winters":
		return robustForecast(g, history, h, period)
	case "seasonal":
		return history[n-1+h-((h+period-1)/period)*period]
	case "mean":
		s := 0.
		for _, v := range history[n-w:] {
			s += v
		}
		return s / float64(w)
	case "ses", "holt":
		s := history[n-w]
		trend := 0.
		for _, v := range history[n-w+1:] {
			old := s
			if g.Kind == "holt" {
				s = a*v + (1-a)*(s+trend)
				trend = b*(s-old) + (1-b)*trend
			} else {
				s = a*v + (1-a)*s
			}
		}
		return s + float64(h)*trend
	case "drift":
		return last + float64(h)*(last-history[n-w])/float64(w-1)
	case "ensemble":
		s := predict(Genome{Kind: "seasonal"}, history, h, period)
		return float64(g.Weight)/100*s + (1-float64(g.Weight)/100)*last
	case "seasonal_drift":
		s := predict(Genome{Kind: "seasonal"}, history, h, period)
		return s + (last-history[n-1-period])*float64(g.Weight)/100
	case "ar1":
		v := history[n-w:]
		mean := 0.
		for _, x := range v {
			mean += x
		}
		mean /= float64(w)
		num, den := 0., 0.
		for i := 1; i < len(v); i++ {
			num += (v[i] - mean) * (v[i-1] - mean)
			den += (v[i-1] - mean) * (v[i-1] - mean)
		}
		if den == 0 {
			return last
		}
		phi := math.Max(-.99, math.Min(.99, num/den))
		return mean + math.Pow(phi, float64(h))*(last-mean)
	default:
		return last
	}
}
func point(g Genome, d Dataset, target, h int) float64 {
	end := target - h + 1
	start := end - window
	if start < 0 {
		start = 0
	}
	p := predict(g, d.Values[start:end], h, d.Period)
	if d.Unit != "degC" {
		return math.Max(0, p)
	}
	return math.Max(-273.15, p)
}

type Metric struct {
	Horizon, Count                                  int
	MAE, RMSE, MASE, Bias, Coverage, Width, Pinball float64
}
type score struct {
	Metrics   []Metric
	Objective float64
}

func scale(d Dataset, total int) float64 {
	end := total * 2 / 5
	s := 0.
	for i := 1; i < end; i++ {
		s += math.Abs(d.Values[i] - d.Values[i-1])
	}
	return s / float64(end-1)
}

// Evaluator alone receives data; candidate representation is a closed value, never executable code.
func grade(ctx context.Context, d Dataset, g Genome, start, end int) (score, error) {
	return gradeLayout(ctx, d, g, start, end, len(d.Values))
}
func gradeLayout(ctx context.Context, d Dataset, g Genome, start, end, total int) (score, error) {
	out := score{Metrics: make([]Metric, 0, 3)}
	if total < 300 || end > len(d.Values) || start < total*55/100 || end-start < 12 {
		return out, errors.New("invalid chronological layout")
	}
	den := scale(d, total)
	if den < 1e-12 {
		return out, errors.New("undefined MASE: constant fitting block")
	}
	for _, h := range horizons {
		cal := []float64{}
		for t := total*2/5 + h - 1; t < total*55/100; t++ {
			cal = append(cal, math.Abs(point(g, d, t, h)-d.Values[t]))
		}
		sort.Float64s(cal)
		radius := cal[int(math.Ceil(.9*float64(len(cal))))-1]
		m := Metric{Horizon: h}
		for t := start + h - 1; t < end; t++ {
			if err := ctx.Err(); err != nil {
				return out, err
			}
			p := point(g, d, t, h)
			actual := d.Values[t]
			e := p - actual
			lo, hi := p-radius, p+radius
			if d.Unit != "degC" {
				lo = math.Max(0, lo)
			} else {
				lo = math.Max(-273.15, lo)
			}
			m.Count++
			m.MAE += math.Abs(e)
			m.RMSE += e * e
			m.Bias += e
			if actual >= lo && actual <= hi {
				m.Coverage++
			}
			m.Width += hi - lo
			m.Pinball += .5 * (pin(actual-lo, .05) + pin(actual-hi, .95))
		}
		n := float64(m.Count)
		m.MAE /= n
		m.RMSE = math.Sqrt(m.RMSE / n)
		m.MASE = m.MAE / den
		m.Bias /= n
		m.Coverage /= n
		m.Width /= n
		m.Pinball /= n
		out.Metrics = append(out.Metrics, m)
		out.Objective += m.MASE / 3
	}
	return out, nil
}
func pin(e, q float64) float64 {
	if e >= 0 {
		return q * e
	}
	return (q - 1) * e
}

type Trial struct {
	ID, Parent, OtherParent, Strategy string
	Genome                            Genome
	Validation                        []Metric
	Objective                         float64
	Disposition                       string
	Island                            int
	Cell                              string `json:",omitempty"`
}
type Report struct {
	Version                                                    string
	Plan                                                       Plan
	Development, Independent                                   DatasetRef
	Trials                                                     []Trial
	Winner                                                     Genome
	WinnerID                                                   string
	Baseline, Holdout, IndependentBaseline, IndependentHoldout []Metric
	Status, Reason                                             string
	Archive                                                    []string
	Pareto                                                     []string
	FailureMemory                                              []string
	StrategyBest                                               map[string]float64
	WorkBound                                                  int64
	Digest                                                     string
	Catalogue                                                  string           `json:",omitempty"`
	Migrations                                                 []Migration      `json:",omitempty"`
	IslandArchive                                              []CellElite      `json:",omitempty"`
	Counterexamples                                            []Counterexample `json:",omitempty"`
}

func pool() []Genome {
	p := []Genome{{Kind: "persistence"}, {Kind: "seasonal"}}
	for _, w := range []int{4, 12, 24, 52, 104} {
		for _, k := range []string{"mean", "drift", "ar1"} {
			p = append(p, Genome{Kind: k, Window: w})
		}
		for _, a := range []int{20, 50, 80} {
			p = append(p, Genome{Kind: "ses", Window: w, Alpha: a}, Genome{Kind: "holt", Window: w, Alpha: a, Beta: 20})
		}
	}
	for _, w := range []int{25, 50, 75, 100} {
		p = append(p, Genome{Kind: "ensemble", Weight: w}, Genome{Kind: "seasonal_drift", Weight: w})
	}
	return p
}
func mutation(r *rand.Rand, g Genome) Genome {
	if r.Intn(4) == 0 {
		return pool()[r.Intn(len(pool()))]
	}
	switch g.Kind {
	case "mean", "drift", "ar1":
		g.Window = []int{4, 12, 24, 52, 104}[r.Intn(5)]
	case "ses", "holt":
		g.Alpha = []int{20, 50, 80}[r.Intn(3)]
		g.Window = []int{4, 12, 24, 52, 104}[r.Intn(5)]
	case "ensemble", "seasonal_drift":
		g.Weight = []int{25, 50, 75, 100}[r.Intn(4)]
	default:
		return pool()[r.Intn(len(pool()))]
	}
	return g
}
func pass(b, c []Metric) bool {
	if len(b) != 3 || len(c) != 3 {
		return false
	}
	gain := 0.
	for i := range b {
		if math.IsNaN(b[i].MAE) || math.IsNaN(c[i].MAE) || math.IsInf(b[i].MAE, 0) || math.IsInf(c[i].MAE, 0) || c[i].MAE < 0 {
			return false
		}
		if b[i].MAE < 1e-12 || c[i].MAE > 1.05*b[i].MAE {
			return false
		}
		gain += 1 - c[i].MAE/b[i].MAE
	}
	return gain/float64(len(b)) >= .02
}
func Run(ctx context.Context, p Plan, a, b Dataset) (Report, error) {
	r := Report{Version: Version, Plan: p, Development: a.ref(), Independent: b.ref(), StrategyBest: map[string]float64{}}
	def := DefaultPlan()
	if !valid(a) || !valid(b) || a.SHA == b.SHA || a.ID == b.ID || p.Budget < 4 || p.Budget > len(pool()) || p.Objective != def.Objective || p.Policy != def.Policy || p.MaxWork < 1 || p.MaxWork > def.MaxWork {
		return r, errors.New("invalid plan or datasets")
	}
	if err := ctx.Err(); err != nil {
		return r, err
	}
	r.WorkBound = int64(3*p.Budget+5) * int64(len(a.Values)+len(b.Values)) * 3 * window * 4
	if r.WorkBound > p.MaxWork {
		return r, errors.New("work budget exceeded")
	}
	r, err := search(ctx, p, a, len(a.Values), r)
	if err != nil {
		return r, err
	}
	// No selection or mutation after this boundary. Only winner and persistence receive holdout scores.
	for _, d := range []Dataset{a, b} {
		base, e := grade(ctx, d, Genome{Kind: "persistence"}, len(d.Values)*3/4, len(d.Values))
		if e != nil {
			return r, e
		}
		win, e := grade(ctx, d, r.Winner, len(d.Values)*3/4, len(d.Values))
		if e != nil {
			return r, e
		}
		if d.ID == a.ID {
			r.Baseline = base.Metrics
			r.Holdout = win.Metrics
		} else {
			r.IndependentBaseline = base.Metrics
			r.IndependentHoldout = win.Metrics
		}
	}
	r.Status = "rejected"
	r.Reason = "predeclared holdout gain/regression gate failed"
	if pass(r.Baseline, r.Holdout) && pass(r.IndependentBaseline, r.IndependentHoldout) {
		r.Status = "challenger_review_only"
		r.Reason = "point-error gate passed; no production promotion"
	}
	r.Digest = hash(canonical(r))
	return r, nil
}

func search(ctx context.Context, p Plan, a Dataset, total int, r Report) (Report, error) {
	rng := rand.New(rand.NewSource(p.Seed))
	candidates := pool()
	archive := map[string]int{}
	best := -1
	evaluate := func(g Genome, strategy, parent, other string) error {
		s, e := gradeLayout(ctx, a, g, total*55/100, total*3/4, total)
		if e != nil {
			return e
		}
		id := fmt.Sprintf("trial-%03d", len(r.Trials))
		t := Trial{ID: id, Parent: parent, OtherParent: other, Strategy: strategy, Genome: g, Validation: s.Metrics, Objective: s.Objective, Disposition: "not_selected", Island: -1}
		r.Trials = append(r.Trials, t)
		i := len(r.Trials) - 1
		if best < 0 || t.Objective < r.Trials[best].Objective {
			best = i
		}
		if v, ok := r.StrategyBest[strategy]; !ok || t.Objective < v {
			r.StrategyBest[strategy] = t.Objective
		}
		if strategy == "evolution" {
			cell := fmt.Sprintf("%s/%d", g.Kind, g.complexity())
			if j, ok := archive[cell]; !ok || t.Objective < r.Trials[j].Objective {
				archive[cell] = i
			}
		}
		return nil
	}
	// Equal trial budget per strategy; grid covers evenly spaced indices, random samples without replacement.
	perm := rng.Perm(len(candidates))
	for i := 0; i < p.Budget; i++ {
		if e := evaluate(candidates[i*len(candidates)/p.Budget], "grid", "", ""); e != nil {
			return r, e
		}
		if e := evaluate(candidates[perm[i%len(perm)]], "random", "", ""); e != nil {
			return r, e
		}
	}
	for i := 0; i < p.Budget; i++ {
		g := candidates[i%len(candidates)]
		parent, other := "", ""
		if i >= 2 {
			keys := make([]string, 0, len(archive))
			for k := range archive {
				keys = append(keys, k)
			}
			sort.Strings(keys)
			a1 := r.Trials[archive[keys[rng.Intn(len(keys))]]]
			parent = a1.ID
			g = mutation(rng, a1.Genome)
			if i%3 == 0 {
				a2 := r.Trials[archive[keys[rng.Intn(len(keys))]]]
				if a2.Genome.Kind == g.Kind && a2.Genome.Window > 0 && g.Window > 0 {
					g.Window = a2.Genome.Window
					other = a2.ID
				}
			}
		}
		if e := evaluate(g, "evolution", parent, other); e != nil {
			return r, e
		}
	}
	r.Winner = r.Trials[best].Genome
	r.WinnerID = r.Trials[best].ID
	r.Trials[best].Disposition = "frozen_for_holdout"
	for i, t := range r.Trials {
		if i != best {
			r.FailureMemory = append(r.FailureMemory, t.ID+": validation objective did not win")
		}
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
	for _, i := range archive {
		r.Archive = append(r.Archive, r.Trials[i].ID)
	}
	sort.Strings(r.Archive)

	return r, nil
}
