package main

import (
	"errors"
	"math"
	"regexp"
	"sort"
	"time"
)

const maxSamples = 16384

var idPattern = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9_.-]{0,99}$`)
var hashPattern = regexp.MustCompile(`^[a-f0-9]{64}$`)
var errInput = errors.New("invalid or unsupported environmental input")

type Source struct {
	ID     string `json:"id"`
	SHA256 string `json:"sha256"`
}
type Series struct {
	Unit      string    `json:"unit"`
	Reference []float64 `json:"reference"`
	Value     float64   `json:"value"`
}
type Optical struct {
	Red []float64 `json:"red"`
	NIR []float64 `json:"nir"`
}
type Radar struct {
	LinearPower []float64 `json:"linear_power"`
}
type Measurement struct {
	SourceID string  `json:"source_id"`
	Value    float64 `json:"value"`
}
type Fusion struct {
	Quantity     string        `json:"quantity"`
	Unit         string        `json:"unit"`
	ObservedAt   string        `json:"observed_at"`
	Measurements []Measurement `json:"measurements"`
}
type Input struct {
	Model      string              `json:"model"`
	Sources    []Source            `json:"sources"`
	Series     *Series             `json:"series,omitempty"`
	Optical    *Optical            `json:"optical,omitempty"`
	Radar      *Radar              `json:"radar,omitempty"`
	Fusion     *Fusion             `json:"fusion,omitempty"`
	Forecast   *Forecast           `json:"forecast,omitempty"`
	Evaluation *ForecastEvaluation `json:"evaluation,omitempty"`
}
type Descriptor struct {
	ID         string `json:"id"`
	Modality   string `json:"modality"`
	Runtime    string `json:"runtime"`
	License    string `json:"license"`
	Evaluation string `json:"evaluation"`
}
type Output struct {
	Model      string             `json:"model"`
	Status     string             `json:"status"`
	Metrics    map[string]float64 `json:"metrics"`
	Confidence string             `json:"confidence"`
	Caveat     string             `json:"caveat"`
	References map[string]string  `json:"references,omitempty"`
}

func registry() []Descriptor {
	return []Descriptor{
		{"environment.series-mad.v1", "scalar_time_series", "local_cpu", "Proprietary", "reference fixtures only"},
		{"environment.ndvi-summary.v1", "optical_reflectance", "local_cpu", "Proprietary", "reference fixtures only"},
		{"environment.sar-power-summary.v1", "aggregate_linear_power", "local_cpu", "Proprietary", "reference fixtures only"},
		{"environment.scalar-fusion.v1", "environmental_measurements", "local_cpu", "Proprietary", "reference fixtures only"},
		{forecastModel, "regular_environmental_series", "local_cpu", "Proprietary", "chronological holdout; empirical intervals only"},
	}
}
func route(i Input) (string, error) {
	n := 0
	m := ""
	if i.Series != nil {
		n++
		m = "environment.series-mad.v1"
	}
	if i.Optical != nil {
		n++
		m = "environment.ndvi-summary.v1"
	}
	if i.Radar != nil {
		n++
		m = "environment.sar-power-summary.v1"
	}
	if i.Fusion != nil {
		n++
		m = "environment.scalar-fusion.v1"
	}
	if i.Forecast != nil {
		n++
		m = forecastModel
	}
	if i.Evaluation != nil {
		n++
		m = evaluationModel
	}
	if n != 1 || (i.Model != "" && i.Model != m) {
		return "", errInput
	}
	return m, nil
}
func finite(v float64) bool { return !math.IsNaN(v) && !math.IsInf(v, 0) && math.Abs(v) <= 1e12 }
func values(v []float64, min int) bool {
	if len(v) < min || len(v) > maxSamples {
		return false
	}
	for _, x := range v {
		if !finite(x) {
			return false
		}
	}
	return true
}
func median(v []float64) float64 {
	a := append([]float64(nil), v...)
	sort.Float64s(a)
	n := len(a)
	if n%2 == 1 {
		return a[n/2]
	}
	return (a[n/2-1] + a[n/2]) / 2
}
func validUnit(u string) bool {
	switch u {
	case "degC", "K", "Pa", "hPa", "percent", "m", "mm", "m3/s", "ug/m3", "W/m2", "ppm":
		return true
	}
	return false
}

// Reject impossible physical measurements. Elevation/water level may be negative.
func physicalValue(unit string, v float64) bool {
	if !finite(v) {
		return false
	}
	switch unit {
	case "percent":
		return v >= 0 && v <= 100
	case "degC":
		return v >= -273.15
	case "K", "Pa", "hPa", "mm", "m3/s", "ug/m3", "W/m2", "ppm":
		return v >= 0
	default:
		return true
	}
}
func Infer(i Input) (Output, error) {
	model, e := route(i)
	if e != nil {
		return Output{}, e
	}
	if len(i.Sources) < 1 || len(i.Sources) > 64 {
		return Output{}, errInput
	}
	ids := map[string]bool{}
	for _, s := range i.Sources {
		if !idPattern.MatchString(s.ID) || !hashPattern.MatchString(s.SHA256) || ids[s.ID] {
			return Output{}, errInput
		}
		ids[s.ID] = true
	}
	o := Output{Model: model, Status: "descriptive_only", Metrics: map[string]float64{}, Confidence: "uncalibrated", Caveat: "Source references are caller-declared, not independently verified; no operational decision or probability of correctness."}
	switch model {
	case forecastModel:
		o.Metrics, e = forecastMetrics(i.Forecast)
		if e != nil {
			return Output{}, e
		}
		o.Status = "forecast_candidate"
		o.Confidence = "empirical_interval_uncalibrated"
		o.Caveat = "Chronological empirical residual interval, not guaranteed coverage; scenario offset is sensitivity only. Caller-declared source references; regular spacing and availability assumed. Not for critical decisions."
	case evaluationModel:
		o.Metrics, e = evaluationMetrics(i.Evaluation)
		if e != nil {
			return Output{}, e
		}
		o.Status = "observed_comparison"
		o.References = map[string]string{"forecast_id": i.Evaluation.ForecastID, "forecast_sha256": i.Evaluation.ForecastDigest}
		o.Caveat = "Observation and source are caller-declared. Single outcome is not a calibration guarantee."
	case "environment.series-mad.v1":
		s := i.Series
		if !validUnit(s.Unit) || !values(s.Reference, 8) || !physicalValue(s.Unit, s.Value) {
			return Output{}, errInput
		}
		for _, v := range s.Reference {
			if !physicalValue(s.Unit, v) {
				return Output{}, errInput
			}
		}
		m := median(s.Reference)
		d := make([]float64, len(s.Reference))
		for j, x := range s.Reference {
			d[j] = math.Abs(x - m)
		}
		mad := median(d)
		o.Metrics = map[string]float64{"median": m, "mad": mad, "value": s.Value, "reference_count": float64(len(d))}
		if mad <= 1e-12 {
			o.Status = "abstain"
			return o, nil
		}
		z := .67448975 * (s.Value - m) / mad
		o.Metrics["robust_z"] = z
		if math.Abs(z) > 3.5 {
			o.Status = "candidate_anomaly"
		} else {
			o.Status = "within_reference"
		}
	case "environment.ndvi-summary.v1":
		p := i.Optical
		if !values(p.Red, 1) || !values(p.NIR, 1) || len(p.Red) != len(p.NIR) {
			return Output{}, errInput
		}
		sum := 0.
		n := 0
		for j, r := range p.Red {
			v := p.NIR[j]
			if r < 0 || r > 1 || v < 0 || v > 1 {
				return Output{}, errInput
			}
			if r+v > 1e-12 {
				sum += (v - r) / (v + r)
				n++
			}
		}
		o.Metrics["valid_count"] = float64(n)
		o.Metrics["invalid_count"] = float64(len(p.Red) - n)
		if n == 0 {
			o.Status = "abstain"
		} else {
			o.Metrics["mean_ndvi"] = sum / float64(n)
		}
	case "environment.sar-power-summary.v1":
		a := i.Radar.LinearPower
		if !values(a, 1) {
			return Output{}, errInput
		}
		sum := 0.
		for _, v := range a {
			if v < 0 {
				return Output{}, errInput
			}
			sum += v
		}
		o.Metrics = map[string]float64{"mean_linear_power": sum / float64(len(a)), "median_linear_power": median(a), "sample_count": float64(len(a))}
	case "environment.scalar-fusion.v1":
		f := i.Fusion
		units := map[string]string{"air_temperature": "degC", "air_pressure": "hPa", "water_level": "m", "relative_humidity": "percent", "rainfall": "mm", "pm25": "ug/m3"}
		if units[f.Quantity] != f.Unit || f.Unit == "" || len(f.Measurements) < 2 || len(f.Measurements) > 64 {
			return Output{}, errInput
		}
		if _, e := time.Parse(time.RFC3339, f.ObservedAt); e != nil {
			return Output{}, errInput
		}
		used := map[string]bool{}
		a := make([]float64, 0, len(f.Measurements))
		for _, m := range f.Measurements {
			if !ids[m.SourceID] || used[m.SourceID] || !physicalValue(f.Unit, m.Value) {
				return Output{}, errInput
			}
			used[m.SourceID] = true
			a = append(a, m.Value)
		}
		sort.Float64s(a)
		o.Metrics = map[string]float64{"median": median(a), "minimum": a[0], "maximum": a[len(a)-1], "range": a[len(a)-1] - a[0], "source_count": float64(len(a))}
	}
	return o, nil
}
