package main

import (
	"math"
	"testing"
)

func TestForecastChronologicalFitAndScenario(t *testing.T) {
	v := make([]float64, 100)
	for i := range v {
		v[i] = float64(i)
	}
	delta := 2.
	f := Forecast{Unit: "degC", StartAt: "2020-01-01T00:00:00Z", StepSeconds: 3600, HorizonSteps: 2, Values: v, ScenarioDelta: &delta}
	m, e := forecastMetrics(&f)
	if e != nil || m["drift_per_step"] != 1 || m["point"] != 101 || m["scenario_point"] != 103 || m["calibration_count"] != 24 {
		t.Fatalf("%+v %v", m, e)
	}
	// Last block must not influence the fitted drift or model selection.
	for i := 75; i < 100; i++ {
		v[i] = 1000
	}
	m, e = forecastMetrics(&f)
	if e != nil || m["drift_per_step"] != 1 || m["validation_drift_mae"] != 0 {
		t.Fatalf("leakage %+v %v", m, e)
	}
}
func TestForecastValidationAndFlatSeries(t *testing.T) {
	v := make([]float64, 100)
	for i := range v {
		v[i] = 10
	}
	f := Forecast{Unit: "degC", StartAt: "2020-01-01T00:00:00Z", StepSeconds: 3600, HorizonSteps: 1, Values: v}
	m, e := forecastMetrics(&f)
	if e != nil || m["point"] != 10 || m["selected_drift"] != 0 || m["interval_radius"] != 0 {
		t.Fatalf("%+v %v", m, e)
	}
	for _, h := range []int{0, 24, 25} {
		f.HorizonSteps = h
		if _, e := forecastMetrics(&f); e == nil {
			t.Fatal("accepted invalid or undersampled horizon", h)
		}
	}
	f.HorizonSteps = 1
	v[1] = math.NaN()
	if _, e := forecastMetrics(&f); e == nil {
		t.Fatal("NaN")
	}
	v[1] = 10
	f.StartAt = "bad"
	if _, e := forecastMetrics(&f); e == nil {
		t.Fatal("timestamp")
	}
}
