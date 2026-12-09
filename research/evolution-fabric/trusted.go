package main

// Trusted research evidence, not a production authorization mechanism.
import (
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"time"
)

const trustSchema = "SWP-trusted-research-v1"
const genesis = "0000000000000000000000000000000000000000000000000000000000000000"
const maxLedger = 1024

var safeID = regexp.MustCompile(`^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$`)

type TrustPolicy struct {
	Schema, Scope     string
	Epoch             uint64
	Custodian, Grader string
}
type Authorization struct {
	Schema, PolicySHA, RunID       string
	Sequence                       uint64
	Previous, EngineSHA, FrozenSHA string
	DatasetSHA                     [3]string
	Signature                      string
	NotBefore                      int64 `json:",omitempty"`
	ExpiresAt                      int64 `json:",omitempty"`
}
type Receipt struct {
	Schema, AuthorizationSHA, Status, GradeSHA string
	Signature                                  string
}
type ledgerState struct {
	Sequence uint64
	Head     string
	IDs      map[string]bool
}

func hexBytes(s string, n int) ([]byte, error) {
	b, e := hex.DecodeString(s)
	if e != nil || len(b) != n || hex.EncodeToString(b) != s {
		return nil, errors.New("invalid canonical hex")
	}
	return b, nil
}
func digestOK(s string) bool { _, e := hexBytes(s, 32); return e == nil }
func (p TrustPolicy) validate() error {
	if p.Schema != trustSchema || !safeID.MatchString(p.Scope) || p.Epoch == 0 || p.Custodian == p.Grader {
		return errors.New("invalid policy or overlapping roles")
	}
	if _, e := hexBytes(p.Custodian, ed25519.PublicKeySize); e != nil {
		return e
	}
	_, e := hexBytes(p.Grader, ed25519.PublicKeySize)
	return e
}
func (a Authorization) validateWindow() error {
	if a.NotBefore == 0 && a.ExpiresAt == 0 {
		return nil
	} // legacy v1
	if a.NotBefore <= 0 || a.ExpiresAt <= a.NotBefore || a.ExpiresAt-a.NotBefore > 86400 {
		return errors.New("invalid authorization window")
	}
	return nil
}
func (a Authorization) checkWindow(now time.Time) error {
	if e := a.validateWindow(); e != nil {
		return e
	}
	if a.NotBefore != 0 && (now.Unix() < a.NotBefore || now.Unix() >= a.ExpiresAt) {
		return errors.New("authorization outside validity window")
	}
	return nil
}
func (a Authorization) validate(p TrustPolicy) error {
	if e := a.validateWindow(); e != nil {
		return e
	}
	if e := p.validate(); e != nil {
		return e
	}
	if a.Schema != trustSchema || a.PolicySHA != hash(canonical(p)) || !safeID.MatchString(a.RunID) || a.Sequence < 1 || a.Sequence > maxLedger || !digestOK(a.Previous) || !digestOK(a.EngineSHA) || !digestOK(a.FrozenSHA) || (a.Sequence == 1) != (a.Previous == genesis) {
		return errors.New("invalid authorization scope or chain")
	}
	for _, s := range a.DatasetSHA {
		if !digestOK(s) {
			return errors.New("invalid dataset commitment")
		}
	}
	return nil
}
func signedBytes(domain string, v any) []byte {
	return append([]byte(trustSchema+"/"+domain+"\x00"), canonical(v)...)
}
func roleKey(k ed25519.PrivateKey, pub string) bool {
	return len(k) == ed25519.PrivateKeySize && hex.EncodeToString(k.Public().(ed25519.PublicKey)) == pub
}
func signAuthorization(a *Authorization, p TrustPolicy, k ed25519.PrivateKey) error {
	if e := a.validate(p); e != nil {
		return e
	}
	if !roleKey(k, p.Custodian) {
		return errors.New("custodian key required")
	}
	a.Signature = ""
	a.Signature = hex.EncodeToString(ed25519.Sign(k, signedBytes("authorization", *a)))
	return nil
}
func verifyAuthorization(a Authorization, p TrustPolicy) error {
	if e := a.validate(p); e != nil {
		return e
	}
	sig, e := hexBytes(a.Signature, ed25519.SignatureSize)
	if e != nil {
		return e
	}
	a.Signature = ""
	pub, _ := hexBytes(p.Custodian, ed25519.PublicKeySize)
	if !ed25519.Verify(pub, signedBytes("authorization", a), sig) {
		return errors.New("authorization signature invalid")
	}
	return nil
}
func (r Receipt) validate(a Authorization, p TrustPolicy) error {
	if e := verifyAuthorization(a, p); e != nil {
		return e
	}
	if r.Schema != trustSchema || r.AuthorizationSHA != hash(canonical(a)) {
		return errors.New("receipt authorization mismatch")
	}
	switch r.Status {
	case "graded_public_research_only":
		if !digestOK(r.GradeSHA) {
			return errors.New("invalid grade digest")
		}
	case "failed_consumed":
		if r.GradeSHA != "" {
			return errors.New("failed receipt has grade")
		}
	default:
		return errors.New("unsupported receipt status")
	}
	return nil
}
func signReceipt(r *Receipt, a Authorization, p TrustPolicy, k ed25519.PrivateKey) error {
	if e := r.validate(a, p); e != nil {
		return e
	}
	if !roleKey(k, p.Grader) {
		return errors.New("grader key required")
	}
	r.Signature = ""
	r.Signature = hex.EncodeToString(ed25519.Sign(k, signedBytes("receipt", *r)))
	return nil
}
func verifyReceipt(r Receipt, a Authorization, p TrustPolicy) error {
	if e := r.validate(a, p); e != nil {
		return e
	}
	sig, e := hexBytes(r.Signature, ed25519.SignatureSize)
	if e != nil {
		return e
	}
	r.Signature = ""
	pub, _ := hexBytes(p.Grader, ed25519.PublicKeySize)
	if !ed25519.Verify(pub, signedBytes("receipt", r), sig) {
		return errors.New("receipt signature invalid")
	}
	return nil
}
func writeJSONNew(path string, v any) error {
	b, e := json.MarshalIndent(v, "", "  ")
	if e != nil {
		return e
	}
	return writeNew(path, b)
}
func privateDir(path string) error {
	s, e := os.Lstat(path)
	if e != nil {
		return e
	}
	if !s.IsDir() || s.Mode().Perm()&0077 != 0 {
		return errors.New("ledger must be a private real directory (0700)")
	}
	return nil
}
func privateKey(path string) (ed25519.PrivateKey, error) {
	s, e := os.Lstat(path)
	if e != nil {
		return nil, e
	}
	if !s.Mode().IsRegular() || s.Mode().Perm()&0077 != 0 {
		return nil, errors.New("key file must be private (0600)")
	}
	b, e := readBounded(path, 128)
	if e != nil {
		return nil, e
	}
	seed, e := hexBytes(string(b), ed25519.SeedSize)
	if e != nil {
		return nil, e
	}
	return ed25519.NewKeyFromSeed(seed), nil
}
func publicKey(path string) (string, error) {
	b, e := readBounded(path, 64)
	if e != nil {
		return "", e
	}
	_, e = hexBytes(string(b), 32)
	return string(b), e
}
func loadPolicy(path, pin string) (TrustPolicy, error) {
	var p TrustPolicy
	if e := decodeFile(path, &p); e != nil {
		return p, e
	}
	if !digestOK(pin) || hash(canonical(p)) != pin {
		return p, errors.New("policy pin mismatch")
	}
	return p, p.validate()
}
func slot(root string, n uint64) string { return filepath.Join(root, fmt.Sprintf("%06d", n)) }

// All directories are operator-controlled; the ledger is local, not a distributed consensus log.
func inspectLedger(root string, p TrustPolicy) (ledgerState, error) {
	st := ledgerState{Head: genesis, IDs: map[string]bool{}}
	if e := privateDir(root); e != nil {
		return st, e
	}
	dir, e := os.ReadDir(root)
	if e != nil {
		return st, e
	}
	if len(dir) > maxLedger {
		return st, errors.New("ledger limit")
	}
	for i, entry := range dir {
		n := uint64(i + 1)
		path := slot(root, n)
		if entry.Name() != filepath.Base(path) || !entry.IsDir() {
			return st, errors.New("ledger gap or unexpected file")
		}
		if e = privateDir(path); e != nil {
			return st, e
		}
		var a Authorization
		var r Receipt
		if e = decodeFile(filepath.Join(path, "authorization.json"), &a); e != nil {
			return st, e
		}
		if e = verifyAuthorization(a, p); e != nil {
			return st, e
		}
		if a.Sequence != n || a.Previous != st.Head || st.IDs[a.RunID] {
			return st, errors.New("ledger fork or repeated run ID")
		}
		if e = decodeFile(filepath.Join(path, "receipt.json"), &r); e != nil {
			return st, errors.New("incomplete consumed slot: operator recovery required")
		}
		if e = verifyReceipt(r, a, p); e != nil {
			return st, e
		}
		files, e := os.ReadDir(path)
		if e != nil {
			return st, e
		}
		expected := 2
		if r.Status == "graded_public_research_only" {
			expected = 3
			b, e := readBounded(filepath.Join(path, "grade.json"), 8<<20)
			if e != nil || hash(b) != r.GradeSHA {
				return st, errors.New("grade artifact missing or altered")
			}
		}
		if len(files) != expected {
			return st, errors.New("unexpected slot files")
		}
		st.Sequence = n
		st.Head = hash(canonical(r))
		st.IDs[a.RunID] = true
	}
	return st, nil
}
func requireHead(st ledgerState, head string) error {
	if !digestOK(head) || st.Head != head {
		return errors.New("externally pinned ledger head mismatch")
	}
	return nil
}
func syncDir(path string) error {
	f, e := os.Open(path)
	if e != nil {
		return e
	}
	defer f.Close()
	return f.Sync()
}
func trustedGrade(ctx context.Context, root, head string, p TrustPolicy, a Authorization, k ed25519.PrivateKey, f Frozen, frozenSHA string, datasets [3]Dataset) (Receipt, error) {
	var r Receipt
	if e := verifyAuthorization(a, p); e != nil {
		return r, e
	}
	if !roleKey(k, p.Grader) {
		return r, errors.New("grader key required")
	}
	if e := a.checkWindow(time.Now()); e != nil {
		return r, e
	}
	st, e := inspectLedger(root, p)
	if e != nil {
		return r, e
	}
	if e = requireHead(st, head); e != nil {
		return r, e
	}
	if a.Sequence != st.Sequence+1 || a.Previous != st.Head || st.IDs[a.RunID] {
		return r, errors.New("authorization stale or already consumed")
	}
	engine, e := engineHash()
	if e != nil {
		return r, e
	}
	if a.EngineSHA != engine || a.FrozenSHA != frozenSHA {
		return r, errors.New("engine or frozen commitment mismatch")
	}
	for i, d := range datasets {
		if a.DatasetSHA[i] != d.SHA {
			return r, errors.New("dataset commitment mismatch")
		}
	}
	if e = a.checkWindow(time.Now()); e != nil {
		return r, e
	}
	path := slot(root, a.Sequence)
	if e = os.Mkdir(path, 0700); e != nil {
		return r, e
	}
	if e = syncDir(root); e != nil {
		return r, e
	}
	if e = writeJSONNew(filepath.Join(path, "authorization.json"), a); e != nil {
		return r, e
	}
	if e = syncDir(path); e != nil {
		return r, e
	}
	// Reserve before grading. Failure consumes the authorization; crash leaves a blocking slot.
	q, gradeErr := privateGrade(ctx, f, datasets[0], datasets[1:])
	r = Receipt{Schema: trustSchema, AuthorizationSHA: hash(canonical(a)), Status: "failed_consumed"}
	if gradeErr == nil {
		b, e := json.MarshalIndent(q, "", "  ")
		if e != nil {
			return r, e
		}
		if e = writeNew(filepath.Join(path, "grade.json"), b); e != nil {
			return r, e
		}
		r.Status = "graded_public_research_only"
		r.GradeSHA = hash(b)
	}
	if e = signReceipt(&r, a, p, k); e != nil {
		return r, e
	}
	if e = writeJSONNew(filepath.Join(path, "receipt.json"), r); e != nil {
		return r, e
	}
	if e = syncDir(path); e != nil {
		return r, e
	}
	return r, gradeErr
}
func readFrozenExact(path string) (Frozen, string, error) {
	var f Frozen
	if e := decodeFile(path, &f); e != nil {
		return f, "", e
	}
	b, e := json.MarshalIndent(f, "", "  ")
	if e != nil {
		return f, "", e
	}
	return f, hash(b), nil
}
func trustedCLI(args []string) error {
	fs := flag.NewFlagSet(args[0], flag.ContinueOnError)
	// Only each command's declared flags are registered; unknown flags fail closed.
	if args[0] == "trust-keygen" {
		key := fs.String("key", "", "new private seed file")
		pub := fs.String("pub", "", "new public key file")
		if e := fs.Parse(args[1:]); e != nil {
			return e
		}
		if fs.NArg() != 0 || *key == "" || *pub == "" || *key == *pub {
			return errors.New("key and pub paths required")
		}
		p, k, e := ed25519.GenerateKey(rand.Reader)
		if e != nil {
			return e
		}
		if e = writeNew(*key, []byte(hex.EncodeToString(k.Seed()))); e != nil {
			return e
		}
		return writeNew(*pub, []byte(hex.EncodeToString(p)))
	}
	if args[0] == "trust-policy" {
		scope := fs.String("scope", "", "research scope")
		epoch := fs.Uint64("epoch", 0, "policy epoch")
		cp := fs.String("custodian-pub", "", "public key")
		gp := fs.String("grader-pub", "", "public key")
		out := fs.String("out", "", "new policy file")
		if e := fs.Parse(args[1:]); e != nil {
			return e
		}
		if fs.NArg() != 0 || *out == "" {
			return errors.New("policy output required")
		}
		c, e := publicKey(*cp)
		if e != nil {
			return e
		}
		g, e := publicKey(*gp)
		if e != nil {
			return e
		}
		p := TrustPolicy{trustSchema, *scope, *epoch, c, g}
		if e = p.validate(); e != nil {
			return e
		}
		if e = writeJSONNew(*out, p); e != nil {
			return e
		}
		fmt.Println("POLICY PIN", hash(canonical(p)))
		return nil
	}
	policy := fs.String("policy", "", "pinned trust policy")
	pin := fs.String("policy-pin", "", "out-of-band canonical policy digest")
	head := fs.String("head", "", "externally pinned previous ledger head")
	if args[0] == "trust-audit" {
		root := fs.String("ledger", "", "private ledger directory")
		if e := fs.Parse(args[1:]); e != nil {
			return e
		}
		if fs.NArg() != 0 {
			return errors.New("unexpected positional arguments")
		}
		p, e := loadPolicy(*policy, *pin)
		if e != nil {
			return e
		}
		st, e := inspectLedger(*root, p)
		if e != nil {
			return e
		}
		if e = requireHead(st, *head); e != nil {
			return e
		}
		fmt.Printf("LEDGER VERIFIED sequence=%d head=%s\n", st.Sequence, st.Head)
		return nil
	}
	if args[0] != "trust-authorize" && args[0] != "trust-grade" {
		return errors.New("unknown trust command")
	}
	key := fs.String("key", "", "role-specific private key")
	frozen := fs.String("frozen", "", "frozen selection")
	dev := fs.String("dev", "", "CO2 CSV")
	sst := fs.String("sst", "", "SST CSV")
	solar := fs.String("solar", "", "solar CSV")
	var id, out, root, auth *string
	var seq *uint64
	var notBefore, expiresAt *int64
	var allowLegacy *bool
	if args[0] == "trust-authorize" {
		id = fs.String("id", "", "unique run ID")
		seq = fs.Uint64("seq", 0, "next sequence")
		notBefore = fs.Int64("not-before", 0, "UTC Unix seconds; both window flags required for bounded authorization")
		expiresAt = fs.Int64("expires-at", 0, "exclusive UTC Unix seconds; max 24 hours")
		out = fs.String("out", "", "new signed authorization file")
	} else {
		root = fs.String("ledger", "", "private ledger directory")
		auth = fs.String("authorization", "", "signed authorization")
		allowLegacy = fs.Bool("allow-legacy-unbounded", false, "explicitly permit historical authorization without validity window")
	}
	if e := fs.Parse(args[1:]); e != nil {
		return e
	}
	if fs.NArg() != 0 || !digestOK(*head) {
		return errors.New("valid head required")
	}
	if args[0] == "trust-authorize" {
		var fromSet, toSet bool
		fs.Visit(func(f *flag.Flag) {
			if f.Name == "not-before" {
				fromSet = true
			}
			if f.Name == "expires-at" {
				toSet = true
			}
		})
		if fromSet != toSet {
			return errors.New("both window flags required")
		}
		if !fromSet {
			*notBefore = time.Now().Unix()
			*expiresAt = *notBefore + 3600
		}
		if *notBefore <= 0 || *expiresAt <= *notBefore {
			return errors.New("new authorizations require a bounded window")
		}
	}
	p, e := loadPolicy(*policy, *pin)
	if e != nil {
		return e
	}
	k, e := privateKey(*key)
	if e != nil {
		return e
	}
	f, fsha, e := readFrozenExact(*frozen)
	if e != nil {
		return e
	}
	a, e := loadDataset(*dev, "mauna-loa-co2", "ppm", 52)
	if e != nil {
		return e
	}
	b, e := loadDataset(*sst, "noaa-nino12-sst", "degC", 12)
	if e != nil {
		return e
	}
	c, e := loadDataset(*solar, "noaa-sunspots", "sunspots", 11)
	if e != nil {
		return e
	}
	data := [3]Dataset{a, b, c}
	if args[0] == "trust-authorize" {
		engine, e := engineHash()
		if e != nil {
			return e
		}
		if f.EngineSHA != engine {
			return errors.New("frozen engine mismatch")
		}
		z := Authorization{Schema: trustSchema, PolicySHA: *pin, RunID: *id, Sequence: *seq, Previous: *head, EngineSHA: engine, FrozenSHA: fsha, DatasetSHA: [3]string{a.SHA, b.SHA, c.SHA}, NotBefore: *notBefore, ExpiresAt: *expiresAt}
		if e = signAuthorization(&z, p, k); e != nil {
			return e
		}
		return writeJSONNew(*out, z)
	}
	var z Authorization
	if e = decodeFile(*auth, &z); e != nil {
		return e
	}
	if z.NotBefore == 0 && z.ExpiresAt == 0 && !*allowLegacy {
		return errors.New("legacy unbounded authorization requires explicit override")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	r, e := trustedGrade(ctx, *root, *head, p, z, k, f, fsha, data)
	if r.Signature != "" {
		fmt.Println("RECEIPT HEAD", hash(canonical(r)), r.Status)
	}
	return e
}
