package main

import (
	"bytes"
	"context"
	"encoding/csv"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"html/template"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"time"
)

func readBounded(path string, limit int64) ([]byte, error) {
	before, e := os.Lstat(path)
	if e != nil {
		return nil, e
	}
	if !before.Mode().IsRegular() || before.Size() > limit {
		return nil, errors.New("input must be a bounded regular file, not a symlink")
	}
	f, e := os.Open(path)
	if e != nil {
		return nil, e
	}
	defer f.Close()
	s, e := f.Stat()
	if e != nil || !s.Mode().IsRegular() || !os.SameFile(before, s) || s.Size() > limit {
		return nil, errors.New("input must be a bounded regular file")
	}
	b, e := io.ReadAll(io.LimitReader(f, limit+1))
	if e != nil || int64(len(b)) > limit {
		return nil, errors.New("input exceeds limit")
	}
	return b, nil
}
func loadDataset(path, id, unit string, period int) (Dataset, error) {
	d := Dataset{ID: id, Unit: unit, Period: period}
	raw, e := readBounded(path, 1<<20)
	if e != nil {
		return d, e
	}
	d.SHA = hash(raw)
	r := csv.NewReader(bytes.NewReader(raw))
	r.FieldsPerRecord = 2
	head, e := r.Read()
	expected := "co2"
	if unit == "degC" {
		expected = "temperature"
	}
	if unit == "sunspots" {
		expected = "sunspots"
	}
	if e != nil || head[0] != "date" || head[1] != expected {
		return d, errors.New("unexpected CSV schema")
	}
	var prev time.Time
	for {
		row, e := r.Read()
		if e == io.EOF {
			break
		}
		if e != nil {
			return d, e
		}
		at, e := time.Parse("2006-01-02", row[0])
		if e != nil {
			return d, e
		}
		v, e := strconv.ParseFloat(row[1], 64)
		if e != nil {
			return d, e
		}
		if unit == "sunspots" && (at.Month() != 1 || at.Day() != 1) {
			return d, errors.New("annual date must be January 1")
		}
		if unit == "degC" && at.Day() != 1 {
			return d, errors.New("monthly date must be first of month")
		}
		if !prev.IsZero() {
			next := prev.AddDate(0, 0, 7)
			if unit == "degC" {
				next = prev.AddDate(0, 1, 0)
			}
			if unit == "sunspots" {
				next = prev.AddDate(1, 0, 0)
			}
			if !at.Equal(next) {
				return d, errors.New("irregular chronology")
			}
		} else {
			d.First = row[0]
		}
		d.Last = row[0]
		prev = at
		d.Values = append(d.Values, v)
		if len(d.Values) > maxSamples {
			return d, errors.New("too many samples")
		}
	}
	if !valid(d) {
		return d, errors.New("invalid dataset")
	}
	return d, nil
}

type Evidence struct {
	EngineSHA, Runtime, GOOS, GOARCH string
	Report                           Report
}

func evidence(ctx context.Context, p Plan, a, b Dataset) (Evidence, error) {
	path, e := os.Executable()
	if e != nil {
		return Evidence{}, e
	}
	raw, e := readBounded(path, 64<<20)
	if e != nil {
		return Evidence{}, e
	}
	r, e := Run(ctx, p, a, b)
	if e != nil {
		return Evidence{}, e
	}
	return Evidence{hash(raw), runtime.Version(), runtime.GOOS, runtime.GOARCH, r}, nil
}
func serialize(e Evidence) ([]byte, error) { return json.MarshalIndent(e, "", "  ") }
func writeNew(path string, b []byte) error {
	f, e := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
	if e != nil {
		return e
	}
	_, e = f.Write(b)
	if e == nil {
		e = f.Sync()
	}
	c := f.Close()
	if e == nil {
		e = c
	}
	return e
}
func run(args []string) error {
	if len(args) > 0 && strings.HasPrefix(args[0], "catalog-") {
		return catalogCLI(args)
	}
	if len(args) > 0 && strings.HasPrefix(args[0], "review-") {
		return reviewCLI(args)
	}
	if len(args) > 0 && strings.HasPrefix(args[0], "trust-") {
		return trustedCLI(args)
	}
	if len(args) > 0 && (args[0] == "prepare" || args[0] == "freeze" || args[0] == "grade" || args[0] == "verify-grade") {
		return qualificationCLI(args)
	}
	if len(args) == 0 || (args[0] != "run" && args[0] != "verify") {
		return errors.New("usage: swp-evolution run|verify -dev CO2.csv -independent SST.csv -out NEW_DIRECTORY")
	}
	fs := flag.NewFlagSet(args[0], flag.ContinueOnError)
	dev := fs.String("dev", "../../services/environment-models/testdata/mauna_loa_weekly.csv", "weekly CO2 CSV")
	ind := fs.String("independent", "testdata/noaa_nino12_monthly.csv", "monthly NOAA temperature CSV")
	out := fs.String("out", "", "new private output directory (run) or existing evidence directory (verify)")
	seed := fs.Int64("seed", 42, "deterministic search seed")
	budget := fs.Int("budget", 32, "trials per strategy, 4–55")
	if e := fs.Parse(args[1:]); e != nil {
		return e
	}
	if fs.NArg() != 0 || *out == "" {
		return errors.New("output directory is required")
	}
	p := DefaultPlan()
	p.Seed = *seed
	p.Budget = *budget
	a, e := loadDataset(*dev, "mauna-loa-co2", "ppm", 52)
	if e != nil {
		return e
	}
	b, e := loadDataset(*ind, "noaa-nino12-sst", "degC", 12)
	if e != nil {
		return e
	}
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	ev, e := evidence(ctx, p, a, b)
	if e != nil {
		return e
	}
	raw, e := serialize(ev)
	if e != nil {
		return e
	}
	var view bytes.Buffer
	if e = reportTemplate.Execute(&view, ev); e != nil {
		return e
	}
	if args[0] == "verify" {
		old, e := readBounded(filepath.Join(*out, "report.json"), 4<<20)
		if e != nil {
			return e
		}
		if !bytes.Equal(old, raw) {
			return errors.New("replay mismatch: evidence, engine, data or plan differs")
		}
		oldHTML, e := readBounded(filepath.Join(*out, "report.html"), 4<<20)
		if e != nil || !bytes.Equal(oldHTML, view.Bytes()) {
			return errors.New("HTML evidence mismatch")
		}
		fmt.Println("REPLAY MATCH", ev.Report.Digest)
		return nil
	}
	if e = os.Mkdir(*out, 0700); e != nil {
		return e
	}
	if e = writeNew(filepath.Join(*out, "report.json"), raw); e != nil {
		return e
	}
	if e = writeNew(filepath.Join(*out, "report.html"), view.Bytes()); e != nil {
		return e
	}
	fmt.Println(ev.Report.Status, ev.Report.Digest)
	return nil
}
func main() {
	if e := run(os.Args[1:]); e != nil {
		fmt.Fprintln(os.Stderr, e)
		os.Exit(1)
	}
}

var reportTemplate = template.Must(template.New("report").Funcs(template.FuncMap{"f": func(v float64) string { return fmt.Sprintf("%.4f", v) }}).Parse(`<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><title>SWP Evolution Fabric — research evidence</title><style>body{font:15px system-ui;color:#17283b;background:#f4f6f9;max-width:1180px;margin:32px auto;padding:0 20px}h1{font-size:30px}h2{font-size:20px;margin-top:32px}section{background:white;border:1px solid #d5dce5;padding:20px;border-radius:8px;margin:12px 0}table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}th,td{text-align:left;padding:7px;border-bottom:1px solid #ddd}th{background:#e8edf4}code{overflow-wrap:anywhere}small{color:#546477}.scroll{overflow-x:auto}</style></head><body><small>SOVEREIGN WORLD PLATFORM / RESEARCH LANE / {{.Report.Version}}</small><h1>Evolution Fabric — experiment evidence</h1><section><h2>{{.Report.Status}}</h2><p>{{.Report.Reason}}. No deployment mechanism exists.</p><p><strong>Frozen candidate:</strong> {{.Report.WinnerID}} / {{.Report.Winner.Kind}} (window {{.Report.Winner.Window}}, alpha {{.Report.Winner.Alpha}}, beta {{.Report.Winner.Beta}}, weight {{.Report.Winner.Weight}})</p><p>Seed {{.Report.Plan.Seed}} · {{len .Report.Trials}} trials · {{.Report.Plan.Objective}}</p><p>{{.Report.Plan.Policy}}</p></section><h2>Independent chronological evaluation</h2><p>Horizons in native dataset steps: weeks for CO₂, months for SST. Interval coverage is empirical, not guaranteed.</p>{{template "metrics" .Report.Baseline}}{{template "metrics" .Report.Holdout}}{{template "metrics" .Report.IndependentBaseline}}{{template "metrics" .Report.IndependentHoldout}}<p>Tables in order: CO₂ persistence, CO₂ frozen challenger, SST persistence, SST frozen challenger.</p><h2>Search strategy comparison (validation MASE)</h2><section>{{range $k,$v:=.Report.StrategyBest}}<p>{{$k}}: {{f $v}}</p>{{end}}</section><h2>Trial lineage</h2><div class="scroll"><table><thead><tr><th>Trial</th><th>Parent</th><th>Other parent</th><th>Strategy</th><th>Genome</th><th>MASE</th><th>Disposition</th></tr></thead><tbody>{{range .Report.Trials}}<tr><td>{{.ID}}</td><td>{{.Parent}}</td><td>{{.OtherParent}}</td><td>{{.Strategy}}</td><td>{{.Genome.Kind}} / {{.Genome.Window}} / {{.Genome.Alpha}} / {{.Genome.Beta}} / {{.Genome.Weight}}</td><td>{{f .Objective}}</td><td>{{.Disposition}}</td></tr>{{end}}</tbody></table></div><h2>Evidence and provenance</h2><section><p>{{.Report.Development.ID}}: {{.Report.Development.Count}} observations, {{.Report.Development.First}} to {{.Report.Development.Last}}<br><code>{{.Report.Development.SHA}}</code></p><p>{{.Report.Independent.ID}}: {{.Report.Independent.Count}} observations, {{.Report.Independent.First}} to {{.Report.Independent.Last}}<br><code>{{.Report.Independent.SHA}}</code></p><p>Engine: <code>{{.EngineSHA}}</code></p><p>Runtime: {{.Runtime}} / {{.GOOS}} / {{.GOARCH}}</p><p>Report digest: <code>{{.Report.Digest}}</code></p><p>SHA-256 is integrity evidence, not an authenticated signature. Report JSON contains the full ledger, archive, Pareto set and rejected trial records.</p></section></body></html>{{define "metrics"}}<div class="scroll"><table><thead><tr><th>Horizon</th><th>N</th><th>MAE</th><th>RMSE</th><th>MASE</th><th>Bias</th><th>Coverage</th><th>Width</th><th>Pinball</th></tr></thead><tbody>{{range .}}<tr><td>{{.Horizon}}</td><td>{{.Count}}</td><td>{{f .MAE}}</td><td>{{f .RMSE}}</td><td>{{f .MASE}}</td><td>{{f .Bias}}</td><td>{{f .Coverage}}</td><td>{{f .Width}}</td><td>{{f .Pinball}}</td></tr>{{end}}</tbody></table></div>{{end}}`))
