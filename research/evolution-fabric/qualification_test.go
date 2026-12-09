package main

import (
	"context"
	"testing"
)

func TestFrozenSelectionNoHoldout(t *testing.T) {
	d := synthetic("a", 10)
	a := publicInput(d)
	for i := len(d.Values) * 3 / 4; i < len(d.Values); i++ {
		d.Values[i] += 100
	}
	b := publicInput(d)
	if hash(canonical(a)) != hash(canonical(b)) {
		t.Fatal("private data in public input")
	}
	p, e := freeze(context.Background(), a)
	if e != nil {
		t.Fatal(e)
	}
	q, e := freeze(context.Background(), b)
	if e != nil {
		t.Fatal(e)
	}
	if hash(canonical(p)) != hash(canonical(q)) {
		t.Fatal("selection changed")
	}
	if len(p.Seeds) != 8 || len(p.Exhaustive) == 0 {
		t.Fatal("missing preregistered comparisons")
	}
	p.Winner = Genome{Kind: "arbitrary"}
	if validateFrozen(p, a) == nil {
		t.Fatal("tampered winner accepted")
	}
}
func TestBootstrapConstantAndPaired(t *testing.T) {
	v := make([]float64, 80)
	for i := range v {
		v[i] = 2
	}
	lo, hi, e := blockCI(context.Background(), v, 12, 42)
	if e != nil || lo != 2 || hi != 2 {
		t.Fatal(lo, hi, e)
	}
	if _, _, e = blockCI(context.Background(), v, 81, 42); e == nil {
		t.Fatal("oversized block")
	}
}
func TestMalformedGate(t *testing.T) {
	if pass(nil, nil) || pass([]Metric{{MAE: 1}}, nil) {
		t.Fatal("invalid metrics passed")
	}
}
