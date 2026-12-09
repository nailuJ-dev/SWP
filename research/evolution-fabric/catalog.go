package main

// A tenant-scoped, immutable research catalogue. The import CLI is an operator
// tool; it verifies the complete anchored ledger before materializing a record.
// A separately pinned snapshot can be served by production, read-only.
import (
	"bytes"
	"crypto/ed25519"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"unicode/utf8"
)

const catalogSchema = "SWP-research-catalog-v1"
const maxCatalogReviews = 64
const maxCatalogBytes = 2 << 20

type CatalogModel struct {
	FrozenSHA string
	Candidate Genome
	State     string
}
type CatalogNode struct{ ID, Kind string }
type CatalogEdge struct{ From, To, Kind string }
type ResearchCatalog struct {
	Schema, Scope, PreviousSHA string
	Reviews                    []ResearchReview
	Models                     []CatalogModel
	Nodes                      []CatalogNode
	Edges                      []CatalogEdge
}

func newCatalog(scope string) ResearchCatalog {
	return ResearchCatalog{Schema: catalogSchema, Scope: scope, PreviousSHA: genesis, Reviews: []ResearchReview{}, Models: []CatalogModel{}, Nodes: []CatalogNode{}, Edges: []CatalogEdge{}}
}
func projectCatalog(scope, previous string, reviews []ResearchReview) (ResearchCatalog, error) {
	c := newCatalog(scope)
	if !safeID.MatchString(scope) || !digestOK(previous) || len(reviews) > maxCatalogReviews {
		return c, errors.New("invalid catalogue scope, predecessor or capacity")
	}
	c.PreviousSHA = previous
	c.Reviews = append(c.Reviews, reviews...)
	sort.Slice(c.Reviews, func(i, j int) bool {
		a, b := c.Reviews[i], c.Reviews[j]
		if a.PolicySHA != b.PolicySHA {
			return a.PolicySHA < b.PolicySHA
		}
		return a.Sequence < b.Sequence
	})
	models := map[string]CatalogModel{}
	nodes := map[string]CatalogNode{}
	edges := map[CatalogEdge]bool{}
	slots := map[string]bool{}
	runs := map[string]bool{}
	node := func(kind, digest string) string {
		id := kind + ":" + digest
		nodes[id] = CatalogNode{id, kind}
		return id
	}
	edge := func(a, b, kind string) { edges[CatalogEdge{a, b, kind}] = true }
	for _, r := range c.Reviews {
		if r.Schema != reviewSchema || r.Scope != scope || r.State != "champion_retained" || !safeID.MatchString(r.RunID) || r.Sequence < 1 || r.Sequence > maxLedger || !digestOK(r.PolicySHA) || !digestOK(r.Head) || !digestOK(r.FrozenSHA) || !digestOK(r.GradeSHA) || !digestOK(r.Reviewer) {
			return c, errors.New("invalid review scope or binding")
		}
		if _, e := hexBytes(r.Signature, ed25519.SignatureSize); e != nil {
			return c, errors.New("invalid review signature encoding")
		}
		if !utf8.ValidString(r.Reason) || strings.TrimSpace(r.Reason) == "" || len(r.Reason) > 1024 || len(r.Datasets) != 3 || !safeID.MatchString(r.Candidate.Kind) {
			return c, errors.New("invalid review content")
		}
		switch r.Decision {
		case "reject", "defer", "request_research":
		default:
			return c, errors.New("forbidden research decision")
		}
		key := fmt.Sprintf("%s/%d", r.PolicySHA, r.Sequence)
		run := r.PolicySHA + "/" + r.RunID
		if slots[key] || runs[run] {
			return c, errors.New("duplicate ledger slot or run")
		}
		slots[key] = true
		runs[run] = true
		m := CatalogModel{r.FrozenSHA, r.Candidate, "research_only"}
		if old, ok := models[r.FrozenSHA]; ok && hash(canonical(old)) != hash(canonical(m)) {
			return c, errors.New("conflicting frozen candidate")
		}
		models[r.FrozenSHA] = m
		review := node("review", hash(canonical(r)))
		candidate := node("frozen_selection", r.FrozenSHA)
		grade := node("grade", r.GradeSHA)
		receipt := node("ledger_receipt", r.Head)
		policy := node("trust_policy", r.PolicySHA)
		edge(review, candidate, "reviews")
		edge(review, grade, "references_grade")
		edge(review, receipt, "anchored_at")
		edge(receipt, policy, "under_policy")
		edge(grade, candidate, "evaluates")
		datasetIDs := map[string]bool{}
		datasetSHAs := map[string]bool{}
		for _, d := range r.Datasets {
			if !safeID.MatchString(d.Dataset.ID) || datasetIDs[d.Dataset.ID] || datasetSHAs[d.Dataset.SHA] || len(d.Horizons) != 3 || !digestOK(d.Dataset.SHA) {
				return c, errors.New("invalid dataset digest")
			}
			datasetIDs[d.Dataset.ID] = true
			datasetSHAs[d.Dataset.SHA] = true
			for i, h := range d.Horizons {
				if h.Baseline.Horizon != horizons[i] || h.Candidate.Horizon != horizons[i] {
					return c, errors.New("invalid dataset horizon")
				}
			}
			edge(grade, node("dataset", d.Dataset.SHA), "evaluated_on")
		}
	}
	for _, m := range models {
		c.Models = append(c.Models, m)
	}
	sort.Slice(c.Models, func(i, j int) bool { return c.Models[i].FrozenSHA < c.Models[j].FrozenSHA })
	for _, n := range nodes {
		c.Nodes = append(c.Nodes, n)
	}
	sort.Slice(c.Nodes, func(i, j int) bool { return c.Nodes[i].ID < c.Nodes[j].ID })
	for e := range edges {
		c.Edges = append(c.Edges, e)
	}
	sort.Slice(c.Edges, func(i, j int) bool {
		a, b := c.Edges[i], c.Edges[j]
		if a.From != b.From {
			return a.From < b.From
		}
		if a.To != b.To {
			return a.To < b.To
		}
		return a.Kind < b.Kind
	})
	return c, nil
}

// Caller must verify the review against independently pinned evidence before append.
func appendCatalog(c ResearchCatalog, scope string, r ResearchReview) (ResearchCatalog, error) {
	if c.Scope != scope || r.Scope != scope {
		return c, errors.New("tenant scope mismatch")
	}
	for _, old := range c.Reviews {
		if old.PolicySHA == r.PolicySHA && (old.Sequence == r.Sequence || old.RunID == r.RunID) {
			if hash(canonical(old)) == hash(canonical(r)) {
				return c, nil
			}
			return c, errors.New("conflicting immutable research review")
		}
	}
	return projectCatalog(scope, c.PreviousSHA, append(append([]ResearchReview{}, c.Reviews...), r))
}
func parseCatalog(raw []byte, pin, scope string) (ResearchCatalog, error) {
	var c ResearchCatalog
	if len(raw) > maxCatalogBytes || !digestOK(pin) || hash(raw) != pin {
		return c, errors.New("catalogue pin or size mismatch")
	}
	if e := json.Unmarshal(raw, &c); e != nil {
		return c, e
	}
	if c.Schema != catalogSchema || c.Scope != scope {
		return c, errors.New("catalogue schema or tenant mismatch")
	}
	expected, e := projectCatalog(scope, c.PreviousSHA, c.Reviews)
	if e != nil {
		return c, e
	}
	b, e := json.MarshalIndent(expected, "", "  ")
	if e != nil || !bytes.Equal(b, raw) {
		return c, errors.New("noncanonical catalogue or inconsistent projection")
	}
	return c, nil
}

// Publish a complete snapshot without overwriting an existing file. Parent directory
// must be a trusted private operator directory on a local filesystem.
func writeCatalog(path string, raw []byte) error {
	f, e := os.CreateTemp(filepath.Dir(path), ".catalog-*")
	if e != nil {
		return e
	}
	defer os.Remove(f.Name())
	if _, e = f.Write(raw); e == nil {
		e = f.Sync()
	}
	ce := f.Close()
	if e == nil {
		e = ce
	}
	if e != nil {
		return e
	}
	if e = os.Link(f.Name(), path); e != nil {
		return e
	}
	dir, e := os.Open(filepath.Dir(path))
	if e != nil {
		return e
	}
	defer dir.Close()
	return dir.Sync()
}
func catalogCLI(args []string) error {
	fs := flag.NewFlagSet(args[0], flag.ContinueOnError)
	tenant := fs.String("tenant", "", "independently configured cell scope")
	previous := fs.String("previous", "", "prior catalogue snapshot (optional for genesis)")
	previousPin := fs.String("previous-pin", "", "external exact SHA-256 pin for prior snapshot")
	out := fs.String("out", "", "new catalogue path")
	policy := fs.String("policy", "", "pinned trust policy")
	pin := fs.String("policy-pin", "", "external policy pin")
	catalogPin := fs.String("catalog-pin", "", "external exact snapshot pin for catalog-verify")
	head := fs.String("head", "", "external ledger head")
	ledger := fs.String("ledger", "", "private ledger directory")
	frozen := fs.String("frozen", "", "original frozen selection")
	pub := fs.String("reviewer-pub", "", "independently trusted reviewer public key")
	review := fs.String("review", "", "signed research review")
	if e := fs.Parse(args[1:]); e != nil {
		return e
	}
	if fs.NArg() != 0 || !safeID.MatchString(*tenant) || *out == "" {
		return errors.New("valid tenant and new output required")
	}
	if args[0] == "catalog-verify" {
		raw, e := readBounded(*out, maxCatalogBytes)
		if e != nil {
			return e
		}
		c, e := parseCatalog(raw, *catalogPin, *tenant)
		if e != nil {
			return e
		}
		fmt.Println("CATALOG VERIFIED", c.Scope, len(c.Reviews))
		return nil
	}
	if args[0] != "catalog-import" {
		return errors.New("unknown catalogue command")
	}
	p, e := loadPolicy(*policy, *pin)
	if e != nil {
		return e
	}
	if p.Scope != *tenant {
		return errors.New("pinned policy does not belong to tenant")
	}
	reviewer, e := publicKey(*pub)
	if e != nil {
		return e
	}
	r, e := verifiedReview(*ledger, *head, *frozen, p, reviewer, *review)
	if e != nil {
		return e
	}
	c := newCatalog(*tenant)
	if (*previous == "") != (*previousPin == "") {
		return errors.New("previous snapshot and pin must be paired")
	}
	if *previous != "" {
		raw, e := readBounded(*previous, maxCatalogBytes)
		if e != nil {
			return e
		}
		c, e = parseCatalog(raw, *previousPin, *tenant)
		if e != nil {
			return e
		}
	}
	before := len(c.Reviews)
	c, e = appendCatalog(c, *tenant, r)
	if e != nil {
		return e
	}
	if *previous != "" && len(c.Reviews) > before {
		c.PreviousSHA = *previousPin
	}
	raw, e := json.MarshalIndent(c, "", "  ")
	if e != nil {
		return e
	}
	if len(raw) > maxCatalogBytes {
		return errors.New("catalogue exceeds size limit")
	}
	if e = writeCatalog(*out, raw); e != nil {
		return e
	}
	fmt.Println("CATALOG", hash(raw), len(c.Reviews))
	return nil
}
