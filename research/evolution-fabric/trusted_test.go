package main

import (
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/hex"
	"os"
	"testing"
)

func TestTrustedRolesAndTamper(t *testing.T) {
	cp, ck, _ := ed25519.GenerateKey(rand.Reader)
	gp, gk, _ := ed25519.GenerateKey(rand.Reader)
	p := TrustPolicy{Schema: trustSchema, Scope: "research-test", Epoch: 1, Custodian: hex.EncodeToString(cp), Grader: hex.EncodeToString(gp)}
	a := Authorization{Schema: trustSchema, PolicySHA: hash(canonical(p)), RunID: "run-1", Sequence: 1, Previous: genesis, EngineSHA: genesis, FrozenSHA: genesis, DatasetSHA: [3]string{genesis, genesis, genesis}}
	if err := signAuthorization(&a, p, ck); err != nil {
		t.Fatal(err)
	}
	if err := verifyAuthorization(a, p); err != nil {
		t.Fatal(err)
	}
	bad := a
	bad.RunID = "run-2"
	if verifyAuthorization(bad, p) == nil {
		t.Fatal("tampering accepted")
	}
	if signAuthorization(&bad, p, gk) == nil {
		t.Fatal("grader authorized itself")
	}
	r := Receipt{Schema: trustSchema, AuthorizationSHA: hash(canonical(a)), Status: "graded_public_research_only", GradeSHA: genesis}
	if err := signReceipt(&r, a, p, gk); err != nil {
		t.Fatal(err)
	}
	if err := verifyReceipt(r, a, p); err != nil {
		t.Fatal(err)
	}
	r.Status = "promoted"
	if verifyReceipt(r, a, p) == nil {
		t.Fatal("promotion accepted")
	}
	if signReceipt(&r, a, p, ck) == nil {
		t.Fatal("custodian signed grade")
	}
	p.Epoch++
	if verifyAuthorization(a, p) == nil {
		t.Fatal("old epoch accepted")
	}
}

func TestSignedFailureConsumesAuthorization(t *testing.T) {
	cp, ck, _ := ed25519.GenerateKey(rand.Reader)
	gp, gk, _ := ed25519.GenerateKey(rand.Reader)
	p := TrustPolicy{Schema: trustSchema, Scope: "research-test", Epoch: 1, Custodian: hex.EncodeToString(cp), Grader: hex.EncodeToString(gp)}
	root := t.TempDir()
	if err := os.Chmod(root, 0700); err != nil {
		t.Fatal(err)
	}
	engine, err := engineHash()
	if err != nil {
		t.Fatal(err)
	}
	ds := [3]Dataset{synthetic("a", 10), synthetic("b", 10), synthetic("c", 10)}
	a := Authorization{Schema: trustSchema, PolicySHA: hash(canonical(p)), RunID: "failure", Sequence: 1, Previous: genesis, EngineSHA: engine, FrozenSHA: genesis, DatasetSHA: [3]string{ds[0].SHA, ds[1].SHA, ds[2].SHA}}
	if err = signAuthorization(&a, p, ck); err != nil {
		t.Fatal(err)
	}
	r, err := trustedGrade(context.Background(), root, genesis, p, a, gk, Frozen{}, genesis, ds)
	if err == nil || r.Status != "failed_consumed" || verifyReceipt(r, a, p) != nil {
		t.Fatal("expected signed failure", r, err)
	}
	st, err := inspectLedger(root, p)
	if err != nil || st.Sequence != 1 || st.Head != hash(canonical(r)) {
		t.Fatal(st, err)
	}
	if _, err = trustedGrade(context.Background(), root, st.Head, p, a, gk, Frozen{}, genesis, ds); err == nil {
		t.Fatal("failed authorization reused")
	}
}
