package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestInputFilesAndNoOverwrite(t *testing.T) {
	d := t.TempDir()
	p := filepath.Join(d, "data")
	if e := os.WriteFile(p, []byte("date,co2\n1985-08-10,NaN\n"), 0600); e != nil {
		t.Fatal(e)
	}
	if _, e := loadDataset(p, "fixture", "ppm", 52); e == nil {
		t.Fatal("accepted NaN")
	}
	if e := writeNew(p, []byte("overwrite")); e == nil {
		t.Fatal("overwrote data")
	}
	q := filepath.Join(d, "link")
	if e := os.Symlink(p, q); e != nil {
		t.Fatal(e)
	}
	if _, e := readBounded(q, 1<<20); e == nil {
		t.Fatal("symlink accepted")
	}
	if _, e := readBounded(p, 1); e == nil {
		t.Fatal("oversize accepted")
	}
	if _, e := loadDataset("testdata/noaa_nino12_monthly.csv", "noaa", "degC", 12); e != nil {
		t.Fatal(e)
	}
	if _, e := loadDataset("../../services/environment-models/testdata/mauna_loa_weekly.csv", "co2", "ppm", 52); e != nil {
		t.Fatal(e)
	}
}
func TestHTMLUntrustedText(t *testing.T) {
	var b strings.Builder
	r := Evidence{Report: Report{Reason: "<script>alert(1)</script>"}}
	if e := reportTemplate.Execute(&b, r); e != nil {
		t.Fatal(e)
	}
	if strings.Contains(b.String(), "<script>") {
		t.Fatal("unescaped HTML")
	}
}
