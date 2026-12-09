package main

import (
	"encoding/csv"
	"math"
	"os"
	"strconv"
	"testing"
	"time"
)

func TestHistoricalCO2Backtest(t *testing.T) {
	f, e := os.Open("testdata/mauna_loa_weekly.csv")
	if e != nil {
		t.Fatal(e)
	}
	defer f.Close()
	rows, e := csv.NewReader(f).ReadAll()
	if e != nil {
		t.Fatal(e)
	}
	if len(rows) != 857 {
		t.Fatal("fixture size")
	}
	values := make([]float64, 0, 856)
	dates := make([]time.Time, 0, 856)
	for _, r := range rows[1:] {
		d, e := time.Parse("2006-01-02", r[0])
		if e != nil {
			t.Fatal(e)
		}
		v, e := strconv.ParseFloat(r[1], 64)
		if e != nil || !physicalValue("ppm", v) {
			t.Fatal(r)
		}
		if len(dates) > 0 && d.Sub(dates[len(dates)-1]) != 7*24*time.Hour {
			t.Fatal("irregular samples")
		}
		dates = append(dates, d)
		values = append(values, v)
	}
	for _, h := range []int{1, 4, 12} {
		mae, persistence, width, hits := 0., 0., 0., 0.
		n := 100
		for target := len(values) - n; target < len(values); target++ {
			origin := target - h
			start := origin - 239
			m, e := forecastMetrics(&Forecast{Unit: "ppm", StartAt: dates[start].Format(time.RFC3339), StepSeconds: 604800, HorizonSteps: h, Values: values[start : origin+1]})
			if e != nil {
				t.Fatal(e)
			}
			if int64(m["target_unix"]) != dates[target].Unix() {
				t.Fatal("target mismatch")
			}
			actual := values[target]
			mae += math.Abs(actual - m["point"])
			persistence += math.Abs(actual - m["persistence_point"])
			width += m["upper"] - m["lower"]
			if actual >= m["lower"] && actual <= m["upper"] {
				hits++
			}
		}
		t.Logf("horizon=%d weeks n=%d MAE=%.4f ppm persistence_MAE=%.4f ppm observed_coverage=%.1f%% mean_interval_width=%.4f ppm", h, n, mae/float64(n), persistence/float64(n), 100*hits/float64(n), width/float64(n))
	}
}
