package main

// A read-only bridge from the trusted research lane to a human review workflow.
// This is not a production registry, and no decision can activate a model.
import (
	"crypto/ed25519"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"path/filepath"
	"strings"
	"unicode/utf8"
)

const reviewSchema = "SWP-research-review-v1"

type ResearchReview struct {
	Schema, Scope, PolicySHA, Head       string
	Sequence                             uint64
	RunID, GradeSHA, FrozenSHA, Reviewer string
	Decision, Reason, State              string
	Candidate                            Genome
	Datasets                             []DatasetEvidence
	Signature                            string
}

func (r ResearchReview) validate(p TrustPolicy, reviewer string) error {
	if e := p.validate(); e != nil {
		return e
	}
	if _, e := hexBytes(reviewer, ed25519.PublicKeySize); e != nil {
		return e
	}
	if reviewer == p.Custodian || reviewer == p.Grader || r.Reviewer != reviewer {
		return errors.New("independent pinned reviewer required")
	}
	if r.Schema != reviewSchema || r.Scope != p.Scope || r.PolicySHA != hash(canonical(p)) || !digestOK(r.Head) || !digestOK(r.GradeSHA) || !digestOK(r.FrozenSHA) || !safeID.MatchString(r.RunID) || r.Sequence < 1 || r.Sequence > maxLedger || r.State != "champion_retained" {
		return errors.New("invalid review binding")
	}
	switch r.Decision {
	case "reject", "defer", "request_research":
	default:
		return errors.New("decision cannot promote a model")
	}
	if !utf8.ValidString(r.Reason) || strings.TrimSpace(r.Reason) == "" || len(r.Reason) > 1024 {
		return errors.New("review reason required, max 1024 bytes")
	}
	return nil
}
func signReview(r *ResearchReview, p TrustPolicy, reviewer string, k ed25519.PrivateKey) error {
	if e := r.validate(p, reviewer); e != nil {
		return e
	}
	if !roleKey(k, reviewer) {
		return errors.New("reviewer key required")
	}
	r.Signature = ""
	r.Signature = hex.EncodeToString(ed25519.Sign(k, signedBytes("research-review", *r)))
	return nil
}
func verifyReview(r ResearchReview, p TrustPolicy, reviewer string) error {
	if e := r.validate(p, reviewer); e != nil {
		return e
	}
	sig, e := hexBytes(r.Signature, ed25519.SignatureSize)
	if e != nil {
		return e
	}
	r.Signature = ""
	pub, _ := hexBytes(reviewer, ed25519.PublicKeySize)
	if !ed25519.Verify(pub, signedBytes("research-review", r), sig) {
		return errors.New("review signature invalid")
	}
	return nil
}

// Latest receipt only: external head/policy pins must be obtained independently.
func reviewEvidence(root, head, frozenPath string, p TrustPolicy, reviewer, decision, reason string) (ResearchReview, error) {
	var r ResearchReview
	st, e := inspectLedger(root, p)
	if e != nil {
		return r, e
	}
	if e = requireHead(st, head); e != nil {
		return r, e
	}
	if st.Sequence == 0 {
		return r, errors.New("empty ledger")
	}
	path := slot(root, st.Sequence)
	var a Authorization
	var receipt Receipt
	var q Qualification
	if e = decodeFile(filepath.Join(path, "authorization.json"), &a); e != nil {
		return r, e
	}
	if e = decodeFile(filepath.Join(path, "receipt.json"), &receipt); e != nil {
		return r, e
	}
	if e = verifyReceipt(receipt, a, p); e != nil {
		return r, e
	}
	if hash(canonical(receipt)) != head || a.Sequence != st.Sequence || receipt.Status != "graded_public_research_only" {
		return r, errors.New("latest receipt is not a completed public grade")
	}
	if e = decodeFile(filepath.Join(path, "grade.json"), &q); e != nil {
		return r, e
	}
	// Canonical file decoder ensures these are the exact bytes that were read.
	b, e := json.MarshalIndent(q, "", "  ")
	if e != nil || hash(b) != receipt.GradeSHA {
		return r, errors.New("grade digest mismatch")
	}
	f, fsha, e := readFrozenExact(frozenPath)
	if e != nil {
		return r, e
	}
	if fsha != a.FrozenSHA || f.EngineSHA != a.EngineSHA || f.Digest != q.FrozenDigest || q.Protocol != qualificationProtocol || f.Protocol != qualificationProtocol || q.Status != "public_research_only" || len(q.Datasets) != 3 {
		return r, errors.New("grade/frozen binding mismatch")
	}
	qsha := q.Digest
	q.Digest = ""
	if qsha != hash(canonical(q)) {
		return r, errors.New("internal grade digest mismatch")
	}
	for i, d := range q.Datasets {
		if d.Dataset.SHA != a.DatasetSHA[i] || len(d.Horizons) != 3 {
			return r, errors.New("dataset/horizon binding mismatch")
		}
		for j, h := range d.Horizons {
			if h.Baseline.Horizon != horizons[j] || h.Candidate.Horizon != horizons[j] {
				return r, errors.New("unexpected horizon")
			}
		}
	}
	r = ResearchReview{Schema: reviewSchema, Scope: p.Scope, PolicySHA: hash(canonical(p)), Head: head, Sequence: st.Sequence, RunID: a.RunID, GradeSHA: receipt.GradeSHA, FrozenSHA: a.FrozenSHA, Reviewer: reviewer, Decision: decision, Reason: reason, State: "champion_retained", Candidate: f.Winner, Datasets: q.Datasets}
	return r, r.validate(p, reviewer)
}
func reviewCLI(args []string) error {
	fs := flag.NewFlagSet(args[0], flag.ContinueOnError)
	if args[0] != "review-create" && args[0] != "review-verify" {
		return errors.New("unknown review command")
	}
	policy := fs.String("policy", "", "pinned trust policy")
	pin := fs.String("policy-pin", "", "external policy pin")
	head := fs.String("head", "", "external latest ledger head")
	root := fs.String("ledger", "", "private ledger directory")
	frozen := fs.String("frozen", "", "original frozen selection")
	pub := fs.String("reviewer-pub", "", "independently trusted reviewer public key file")
	file := fs.String("review", "", "review JSON file")
	var key, decision, reason *string
	if args[0] == "review-create" {
		key = fs.String("key", "", "reviewer private seed")
		decision = fs.String("decision", "", "reject, defer or request_research")
		reason = fs.String("reason", "", "human rationale")
	}
	if e := fs.Parse(args[1:]); e != nil {
		return e
	}
	if fs.NArg() != 0 || *file == "" {
		return errors.New("review path required")
	}
	p, e := loadPolicy(*policy, *pin)
	if e != nil {
		return e
	}
	reviewer, e := publicKey(*pub)
	if e != nil {
		return e
	}
	if args[0] == "review-create" {
		r, e := reviewEvidence(*root, *head, *frozen, p, reviewer, *decision, *reason)
		if e != nil {
			return e
		}
		k, e := privateKey(*key)
		if e != nil {
			return e
		}
		if e = signReview(&r, p, reviewer, k); e != nil {
			return e
		}
		return writeJSONNew(*file, r)
	}
	actual, e := verifiedReview(*root, *head, *frozen, p, reviewer, *file)
	if e != nil {
		return e
	}
	fmt.Println("REVIEW VERIFIED", actual.RunID, actual.State, actual.Decision)
	return nil
}

// Return the exact signed review only after checking the externally anchored ledger projection.
func verifiedReview(root, head, frozen string, p TrustPolicy, reviewer, file string) (ResearchReview, error) {
	var actual ResearchReview
	if e := decodeFile(file, &actual); e != nil {
		return actual, e
	}
	if e := verifyReview(actual, p, reviewer); e != nil {
		return actual, e
	}
	expected, e := reviewEvidence(root, head, frozen, p, reviewer, actual.Decision, actual.Reason)
	if e != nil {
		return actual, e
	}
	unsigned := actual
	unsigned.Signature = ""
	if hash(canonical(unsigned)) != hash(canonical(expected)) {
		return actual, errors.New("review does not match pinned ledger projection")
	}
	return actual, nil
}
