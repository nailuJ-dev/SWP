package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"math"
	"math/rand"
	"os"
	"runtime"
	"sort"
	"time"
)

// PublicSlice contains only the development observations; neither the private
// values nor their full-file digest cross the selection boundary.
type PublicSlice struct {
	ID, Unit      string
	Period, Total int
	Values        []float64
}

func publicInput(d Dataset) PublicSlice {
	return PublicSlice{d.ID, d.Unit, d.Period, len(d.Values), append([]float64(nil), d.Values[:len(d.Values)*3/4]...)}
}
func (p PublicSlice) dataset() Dataset {
	return Dataset{ID: p.ID, Unit: p.Unit, Period: p.Period, Values: p.Values, SHA: hash(canonical(p))}
}
func (p PublicSlice) validate() error {
	if p.Total < 300 || p.Total > maxSamples || len(p.Values) != p.Total*3/4 || p.ID == "" || len(p.ID) > 100 || p.Period < 2 || p.Period > 52 || (p.Unit != "ppm" && p.Unit != "degC" && p.Unit != "sunspots") {
		return errors.New("invalid public slice")
	}
	for _, x := range p.Values {
		if math.IsNaN(x) || math.IsInf(x, 0) || math.Abs(x) > 1e6 || (p.Unit != "degC" && x < 0) || (p.Unit == "degC" && x < -273.15) {
			return errors.New("invalid public values")
		}
	}
	return nil
}

var seeds = [...]int64{7, 19, 42, 73, 101, 137, 211, 307}

const qualificationProtocol = "SWP-Q3-public-retrospective-v1"

type CatalogueScore struct {
	Genome Genome
	MASE   float64
}
type Frozen struct {
	Protocol, PublicSHA string
	EngineSHA, Runtime  string
	Seeds               []int64
	Searches            []Report
	Exhaustive          []CatalogueScore
	Winner              Genome
	WinnerMASE          float64
	Digest              string
}

func freeze(ctx context.Context, p PublicSlice) (Frozen, error) {
	f := Frozen{Protocol: qualificationProtocol}
	if e := p.validate(); e != nil {
		return f, e
	}
	a := p.dataset()
	f.PublicSHA = a.SHA
	var err error
	f.EngineSHA, err = engineHash()
	if err != nil {
		return f, err
	}
	f.Runtime = runtime.Version() + "/" + runtime.GOOS + "/" + runtime.GOARCH
	f.WinnerMASE = math.MaxFloat64
	for _, seed := range seeds {
		plan := DefaultPlan()
		plan.Seed = seed
		r, e := advancedSearch(ctx, p, seed, plan.Budget)
		if e != nil {
			return f, e
		}
		f.Seeds = append(f.Seeds, seed)
		f.Searches = append(f.Searches, r)
		for _, t := range r.Trials {
			if t.Objective < f.WinnerMASE {
				f.WinnerMASE = t.Objective
				f.Winner = t.Genome
			}
		}
	}
	for _, g := range advancedPool() {
		s, e := gradeLayout(ctx, a, g, p.Total*55/100, p.Total*3/4, p.Total)
		if e != nil {
			return f, e
		}
		f.Exhaustive = append(f.Exhaustive, CatalogueScore{g, s.Objective})
	}
	f.Digest = hash(canonical(f))
	return f, nil
}
func engineHash() (string, error) {
	path, e := os.Executable()
	if e != nil {
		return "", e
	}
	b, e := readBounded(path, 64<<20)
	if e != nil {
		return "", e
	}
	return hash(b), nil
}
func validateFrozen(f Frozen, p PublicSlice) error {
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	return validateFrozenContext(ctx, f, p)
}
func validateFrozenContext(ctx context.Context, f Frozen, p PublicSlice) error {
	if e := p.validate(); e != nil {
		return e
	}
	digest := f.Digest
	f.Digest = ""
	if digest != hash(canonical(f)) || f.Protocol != qualificationProtocol || f.PublicSHA != hash(canonical(p)) {
		return errors.New("frozen manifest integrity or protocol mismatch")
	}
	engine, e := engineHash()
	if e != nil {
		return e
	}
	if f.EngineSHA != engine || f.Runtime != runtime.Version()+"/"+runtime.GOOS+"/"+runtime.GOARCH {
		return errors.New("engine or runtime mismatch")
	}
	catalogue := advancedPool()
	allowed := map[Genome]bool{}
	for _, g := range catalogue {
		allowed[g] = true
	}
	if len(f.Seeds) != len(seeds) || len(f.Searches) != len(seeds) || len(f.Exhaustive) != len(catalogue) {
		return errors.New("incomplete selection evidence")
	}
	best := math.MaxFloat64
	var winner Genome
	for i, s := range seeds {
		r := f.Searches[i]
		plan := DefaultPlan()
		plan.Seed = s
		if f.Seeds[i] != s || r.Plan != plan || r.Version != Version || r.Development != p.dataset().ref() || len(r.Trials) != 96 {
			return errors.New("selection plan mismatch")
		}
		for _, t := range r.Trials {
			if !allowed[t.Genome] || math.IsNaN(t.Objective) || math.IsInf(t.Objective, 0) || t.Objective < 0 {
				return errors.New("invalid trial")
			}
			if t.Objective < best {
				best = t.Objective
				winner = t.Genome
			}
		}
	}
	for i, v := range f.Exhaustive {
		if v.Genome != catalogue[i] || math.IsNaN(v.MASE) || math.IsInf(v.MASE, 0) || v.MASE < 0 {
			return errors.New("invalid exhaustive comparison")
		}
	}
	if winner != f.Winner || best != f.WinnerMASE {
		return errors.New("winner inconsistent with selection evidence")
	}
	replayed, e := freeze(ctx, p)
	if e != nil {
		return e
	}
	if replayed.Digest != digest {
		return errors.New("public selection replay mismatch")
	}
	return nil
}

// Circular moving-block bootstrap on paired absolute-error differences.
// A negative delta favours the challenger. Descriptive only: dependent data,
// multiple horizons and historical reuse preclude a confirmatory claim.
func blockCI(ctx context.Context, v []float64, block int, seed int64) (float64, float64, error) {
	if len(v) < 2 || block < 1 || block > len(v) {
		return 0, 0, errors.New("invalid bootstrap layout")
	}
	for _, x := range v {
		if math.IsNaN(x) || math.IsInf(x, 0) {
			return 0, 0, errors.New("nonfinite loss")
		}
	}
	rng := rand.New(rand.NewSource(seed))
	dist := make([]float64, 2000)
	for i := range dist {
		if e := ctx.Err(); e != nil {
			return 0, 0, e
		}
		sum := 0.
		n := 0
		for n < len(v) {
			start := rng.Intn(len(v))
			for j := 0; j < block && n < len(v); j++ {
				sum += v[(start+j)%len(v)]
				n++
			}
		}
		dist[i] = sum / float64(n)
	}
	sort.Float64s(dist)
	return dist[49], dist[1949], nil
}

type HorizonEvidence struct {
	Baseline, Candidate             Metric
	MeanLossDelta, Lower95, Upper95 float64
	Block                           int
}
type DatasetEvidence struct {
	Dataset                                    DatasetRef
	Horizons                                   []HorizonEvidence
	PointGate, CoverageGate, DescriptiveCIGate bool
}
type Qualification struct {
	Protocol, FrozenDigest, Status string
	Datasets                       []DatasetEvidence
	Digest                         string
}

func privateGrade(ctx context.Context, f Frozen, a Dataset, others []Dataset) (Qualification, error) {
	q := Qualification{Protocol: qualificationProtocol, FrozenDigest: f.Digest, Status: "public_research_only"}
	if !valid(a) {
		return q, errors.New("invalid development dataset")
	}
	if e := validateFrozenContext(ctx, f, publicInput(a)); e != nil {
		return q, e
	}
	if len(others) != 2 {
		return q, errors.New("two independent datasets required")
	}
	seen := map[string]bool{}
	ids := map[string]bool{}
	for _, d := range append([]Dataset{a}, others...) {
		if !valid(d) || seen[d.SHA] || ids[d.ID] {
			return q, errors.New("invalid or repeated dataset")
		}
		seen[d.SHA] = true
		ids[d.ID] = true
		start := len(d.Values) * 3 / 4
		end := len(d.Values)
		base, e := grade(ctx, d, Genome{Kind: "persistence"}, start, end)
		if e != nil {
			return q, e
		}
		cand, e := grade(ctx, d, f.Winner, start, end)
		if e != nil {
			return q, e
		}
		x := DatasetEvidence{Dataset: d.ref(), PointGate: pass(base.Metrics, cand.Metrics), CoverageGate: true, DescriptiveCIGate: true}
		for i, h := range horizons {
			delta := []float64{}
			sum := 0.
			for t := start + h - 1; t < end; t++ {
				v := math.Abs(point(f.Winner, d, t, h)-d.Values[t]) - math.Abs(point(Genome{Kind: "persistence"}, d, t, h)-d.Values[t])
				delta = append(delta, v)
				sum += v
			}
			block := int(math.Ceil(math.Sqrt(float64(len(delta)))))
			if h > block {
				block = h
			}
			if block > len(delta) {
				block = len(delta)
			}
			lo, hi, e := blockCI(ctx, delta, block, 4200+int64(h))
			if e != nil {
				return q, e
			}
			x.Horizons = append(x.Horizons, HorizonEvidence{base.Metrics[i], cand.Metrics[i], sum / float64(len(delta)), lo, hi, block})
			if cand.Metrics[i].Coverage < .8 {
				x.CoverageGate = false
			}
			if hi > 0 {
				x.DescriptiveCIGate = false
			}
		}
		q.Datasets = append(q.Datasets, x)
	}
	q.Digest = hash(canonical(q))
	return q, nil
}
func decodeFile(path string, v any) error {
	b, e := readBounded(path, 8<<20)
	if e != nil {
		return e
	}
	d := json.NewDecoder(bytes.NewReader(b))
	d.DisallowUnknownFields()
	if e = d.Decode(v); e != nil {
		return e
	}
	if e = d.Decode(new(any)); e != io.EOF {
		return errors.New("trailing JSON")
	}
	encoded, e := json.MarshalIndent(v, "", "  ")
	if e != nil || !bytes.Equal(b, encoded) {
		return errors.New("noncanonical JSON (including duplicate keys)")
	}
	return nil
}
func qualificationCLI(args []string) error {
	fs := flag.NewFlagSet(args[0], flag.ContinueOnError)
	dev := fs.String("dev", "", "development CSV (custodian only)")
	pub := fs.String("public", "", "public slice")
	frozen := fs.String("frozen", "", "frozen selection")
	expected := fs.String("expected-sha", "", "custodian-pinned SHA-256 of exact frozen file")
	sst := fs.String("sst", "", "independent SST CSV")
	solar := fs.String("solar", "", "independent solar CSV")
	out := fs.String("out", "", "new output file (existing for verify-grade)")
	if e := fs.Parse(args[1:]); e != nil {
		return e
	}
	if *out == "" || fs.NArg() != 0 {
		return errors.New("output required")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	var result any
	switch args[0] {
	case "prepare":
		if *dev == "" || *pub != "" || *frozen != "" || *sst != "" || *solar != "" || *expected != "" {
			return errors.New("prepare requires only dev and out")
		}
		a, e := loadDataset(*dev, "mauna-loa-co2", "ppm", 52)
		if e != nil {
			return e
		}
		result = publicInput(a)
	case "freeze":
		if *pub == "" || *dev != "" || *frozen != "" || *sst != "" || *solar != "" || *expected != "" {
			return errors.New("freeze accepts public slice only")
		}
		var p PublicSlice
		if e := decodeFile(*pub, &p); e != nil {
			return e
		}
		f, e := freeze(ctx, p)
		if e != nil {
			return e
		}
		result = f
	case "grade", "verify-grade":
		if *dev == "" || *frozen == "" || *sst == "" || *solar == "" || *pub != "" || len(*expected) != 64 {
			return errors.New("grade requires frozen selection, custodian SHA and three datasets")
		}
		var f Frozen
		if e := decodeFile(*frozen, &f); e != nil {
			return e
		}
		bFrozen, e := json.MarshalIndent(f, "", "  ")
		if e != nil || hash(bFrozen) != *expected {
			return errors.New("custodian commitment mismatch")
		}
		a, e := loadDataset(*dev, "mauna-loa-co2", "ppm", 52)
		if e != nil {
			return e
		}
		b, e := loadDataset(*sst, "noaa-nino12-sst", "degC", 12)
		if e != nil {
			return e
		}
		c, e := loadDataset(*solar, "noaa-sunspots", "sunspots", 11)
		if e != nil {
			return e
		}
		q, e := privateGrade(ctx, f, a, []Dataset{b, c})
		if e != nil {
			return e
		}
		result = q
	default:
		return errors.New("unknown qualification action")
	}
	raw, e := json.MarshalIndent(result, "", "  ")
	if e != nil {
		return e
	}
	if args[0] == "verify-grade" {
		old, e := readBounded(*out, 8<<20)
		if e != nil {
			return e
		}
		if !bytes.Equal(raw, old) {
			return errors.New("qualification replay mismatch")
		}
		fmt.Println("QUALIFICATION REPLAY MATCH")
		return nil
	}
	return writeNew(*out, raw)
}
