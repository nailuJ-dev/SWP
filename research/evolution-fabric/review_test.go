package main

import (
	"crypto/ed25519"
	"crypto/rand"
	"encoding/hex"
	"testing"
	"time"
)

func TestAuthorizationWindow(t *testing.T) {
	now := time.Unix(1800000000, 0)
	a := Authorization{NotBefore: now.Unix(), ExpiresAt: now.Unix() + 60}
	for _, tc := range []struct {
		at time.Time
		ok bool
	}{{now.Add(-time.Second), false}, {now, true}, {now.Add(59 * time.Second), true}, {now.Add(time.Minute), false}} {
		if (a.checkWindow(tc.at) == nil) != tc.ok {
			t.Fatalf("window at %v", tc.at)
		}
	}
	a.ExpiresAt = 0
	if a.checkWindow(now) == nil {
		t.Fatal("partial window accepted")
	}
	a.ExpiresAt = a.NotBefore + 86401
	if a.checkWindow(now) == nil {
		t.Fatal("oversized window accepted")
	}
	if (Authorization{}).checkWindow(now) != nil {
		t.Fatal("legacy compatibility broken")
	}
}

func TestReviewSignatureAndRoles(t *testing.T) {
	cp, ck, _ := ed25519.GenerateKey(rand.Reader)
	gp, _, _ := ed25519.GenerateKey(rand.Reader)
	rp, rk, _ := ed25519.GenerateKey(rand.Reader)
	p := TrustPolicy{Schema: trustSchema, Scope: "cell", Epoch: 1, Custodian: hex.EncodeToString(cp), Grader: hex.EncodeToString(gp)}
	reviewer := hex.EncodeToString(rp)
	r := ResearchReview{Schema: reviewSchema, Scope: p.Scope, PolicySHA: hash(canonical(p)), Head: genesis, Sequence: 1, RunID: "run-1", GradeSHA: genesis, FrozenSHA: genesis, Reviewer: reviewer, Decision: "request_research", Reason: "new dataset needed", State: "champion_retained", Candidate: Genome{Kind: "persistence"}}
	if e := signReview(&r, p, reviewer, rk); e != nil {
		t.Fatal(e)
	}
	if e := verifyReview(r, p, reviewer); e != nil {
		t.Fatal(e)
	}
	bad := r
	bad.Decision = "promote"
	if verifyReview(bad, p, reviewer) == nil {
		t.Fatal("promotion accepted")
	}
	bad = r
	bad.Reason = "altered"
	if verifyReview(bad, p, reviewer) == nil {
		t.Fatal("tampering accepted")
	}
	if signReview(&r, p, p.Custodian, ck) == nil {
		t.Fatal("custodian reviewer accepted")
	}
	if verifyReview(r, p, p.Grader) == nil {
		t.Fatal("incorrect reviewer pin accepted")
	}
}
