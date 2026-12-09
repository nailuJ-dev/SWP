package main

import (
	"encoding/json"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
)

func TestForecastHTTPContract(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	s := newTestService(t, dir, strings.Repeat("a", 64))
	srv := httptest.NewServer(s.Handler())
	defer srv.Close()
	history := make([]float64, 100)
	for i := range history {
		history[i] = float64(i)
	}
	body, _ := json.Marshal(map[string]any{"sources": []Source{{"synthetic", strings.Repeat("a", 64)}}, "forecast": map[string]any{"unit": "degC", "start_at": "2020-01-01T00:00:00Z", "step_seconds": 3600, "horizon_steps": 2, "values": history}})
	c, b := request(t, srv, "POST", "/infer", testToken, "cell-test", body)
	if c != 200 {
		t.Fatalf("forecast rejected: %d %s", c, b)
	}
	var r Receipt
	if e := json.Unmarshal(b, &r); e != nil {
		t.Fatal(e)
	}
	if r.Output.Metrics["point"] != 101 || r.Output.Metrics["lower"] != 101 || r.Output.Metrics["upper"] != 101 {
		t.Fatalf("unexpected forecast %+v", r.Output)
	}
	c, b = request(t, srv, "POST", "/replay/"+r.ID, testToken, "cell-test", []byte(`{}`))
	if c != 200 || !strings.Contains(string(b), `"match":true`) {
		t.Fatalf("replay %d %s", c, b)
	}
}

func TestForecastEvaluationAndBoundaries(t *testing.T) {
	dir := t.TempDir()
	os.Chmod(dir, 0700)
	s := newTestService(t, dir, strings.Repeat("a", 64))
	srv := httptest.NewServer(s.Handler())
	defer srv.Close()
	history := make([]float64, 100)
	for i := range history {
		history[i] = float64(i)
	}
	in := testInput(forecastModel)
	in.Forecast = &Forecast{Unit: "degC", StartAt: "2020-01-01T00:00:00Z", StepSeconds: 3600, HorizonSteps: 2, Values: history}
	body, _ := json.Marshal(in)
	c, b := request(t, srv, "POST", "/infer", testToken, "cell-test", body)
	if c != 200 {
		t.Fatal(c, string(b))
	}
	var r Receipt
	json.Unmarshal(b, &r)
	value := 102.
	obs := Observation{TargetAt: "2020-01-05T05:00:00Z", Unit: "degC", Value: &value, Source: in.Sources[0]}
	ob, _ := json.Marshal(obs)
	c, b = request(t, srv, "POST", "/evaluate/"+r.ID, testToken, "cell-test", ob)
	if c != 200 {
		t.Fatal(c, string(b))
	}
	var ev Receipt
	json.Unmarshal(b, &ev)
	if ev.Output.Metrics["absolute_error"] != 1 || ev.Output.Metrics["persistence_absolute_error"] != 3 || ev.Output.Metrics["interval_hit"] != 0 || ev.Output.References["forecast_sha256"] != r.Digest {
		t.Fatal(ev)
	}
	c, b = request(t, srv, "POST", "/replay/"+ev.ID, testToken, "cell-test", []byte(`{}`))
	if c != 200 || !strings.Contains(string(b), `"match":true`) {
		t.Fatal(c, string(b))
	}
	obs.TargetAt = "2020-01-05T06:00:00Z"
	ob, _ = json.Marshal(obs)
	c, _ = request(t, srv, "POST", "/evaluate/"+r.ID, testToken, "cell-test", ob)
	if c != 400 {
		t.Fatal(c)
	}
	obs.TargetAt = "2020-01-05T05:00:00Z"
	obs.Value = nil
	ob, _ = json.Marshal(obs)
	c, _ = request(t, srv, "POST", "/evaluate/"+r.ID, testToken, "cell-test", ob)
	if c != 400 {
		t.Fatal(c)
	}
	c, _ = request(t, srv, "POST", "/evaluate/"+r.ID, testToken, "other", ob)
	if c != 403 {
		t.Fatal(c)
	}
	in.Forecast.StartAt = "2099-01-01T00:00:00Z"
	body, _ = json.Marshal(in)
	c, _ = request(t, srv, "POST", "/infer", testToken, "cell-test", body)
	if c != 400 {
		t.Fatal("future history accepted", c)
	}
	// The public infer endpoint must not accept caller-constructed evaluation metadata.
	record, _, err := s.load(ev.ID)
	if err != nil {
		t.Fatal(err)
	}
	body, _ = json.Marshal(record.Input)
	c, _ = request(t, srv, "POST", "/infer", testToken, "cell-test", body)
	if c != 400 {
		t.Fatal("forged evaluation accepted", c)
	}
}
