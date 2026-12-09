package main

import (
	"math"
	"testing"
)

func testInput(model string) Input {
	return Input{Model: model, Sources: []Source{{ID: "fixture", SHA256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}}
}
func TestSeriesRobust(t *testing.T) {
	in := testInput("environment.series-mad.v1")
	in.Series = &Series{Unit: "degC", Reference: []float64{10, 11, 12, 10, 11, 12, 10, 11}, Value: 30}
	out, err := Infer(in)
	if err != nil || out.Status != "candidate_anomaly" || out.Metrics["median"] != 11 {
		t.Fatalf("unexpected: %+v %v", out, err)
	}
	in.Series.Reference = []float64{10, 10, 10, 10, 10, 10, 10, 10}
	out, err = Infer(in)
	if err != nil || out.Status != "abstain" {
		t.Fatalf("flat baseline: %+v %v", out, err)
	}
}
func TestNDVI(t *testing.T) {
	in := testInput("environment.ndvi-summary.v1")
	in.Optical = &Optical{Red: []float64{.2, .1, 0}, NIR: []float64{.6, .3, 0}}
	out, err := Infer(in)
	if err != nil || math.Abs(out.Metrics["mean_ndvi"]-.5) > 1e-12 || out.Metrics["valid_count"] != 2 {
		t.Fatalf("%+v %v", out, err)
	}
	in.Optical.Red = []float64{.2}
	if _, err = Infer(in); err == nil {
		t.Fatal("unequal shapes")
	}
}
func TestFusion(t *testing.T) {
	in := testInput("environment.scalar-fusion.v1")
	in.Sources = append(in.Sources, Source{ID: "fixture2", SHA256: in.Sources[0].SHA256}, Source{ID: "fixture3", SHA256: in.Sources[0].SHA256})
	in.Fusion = &Fusion{Quantity: "air_temperature", Unit: "degC", ObservedAt: "2026-12-05T00:00:00Z", Measurements: []Measurement{{"fixture", 10}, {"fixture2", 12}, {"fixture3", 100}}}
	out, err := Infer(in)
	if err != nil || out.Metrics["median"] != 12 || out.Metrics["range"] != 90 {
		t.Fatalf("%+v %v", out, err)
	}
	in.Fusion.Measurements[2].SourceID = "fixture"
	if _, err = Infer(in); err == nil {
		t.Fatal("duplicate source accepted")
	}
}
func TestValidation(t *testing.T) {
	in := testInput("unknown")
	if _, err := Infer(in); err == nil {
		t.Fatal("unknown model")
	}
	in.Model = "environment.series-mad.v1"
	in.Series = &Series{Unit: "degC", Reference: []float64{1, 2, 3, 4, 5, 6, 7, math.Inf(1)}, Value: 1}
	if _, err := Infer(in); err == nil {
		t.Fatal("nonfinite value")
	}
	in.Series.Reference[7] = 8
	in.Optical = &Optical{}
	if _, err := Infer(in); err == nil {
		t.Fatal("multiple payloads")
	}
}
func TestSAR(t *testing.T) {
	in := testInput("environment.sar-power-summary.v1")
	in.Radar = &Radar{LinearPower: []float64{1, 3, 5}}
	o, e := Infer(in)
	if e != nil || o.Metrics["mean_linear_power"] != 3 {
		t.Fatalf("%+v %v", o, e)
	}
	in.Radar.LinearPower[0] = -1
	if _, e = Infer(in); e == nil {
		t.Fatal("negative power")
	}
}
