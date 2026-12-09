package main

import (
	"bytes"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"syscall"
	"time"
	"unicode/utf8"
)

const MaxBody = 1 << 20
const maxCapture = 2 << 20

var captureID = regexp.MustCompile(`^[a-f0-9]{32}$`)
var errQuota = errors.New("capture quota exhausted")
var errIntegrity = errors.New("capture integrity or engine mismatch")

type Record struct {
	Schema     int    `json:"schema"`
	ID         string `json:"id"`
	Tenant     string `json:"tenant"`
	Actor      string `json:"actor"`
	Engine     string `json:"engine_sha256"`
	CapturedAt string `json:"captured_at"`
	Input      Input  `json:"input"`
	Output     Output `json:"output"`
}
type Sealed struct {
	Payload json.RawMessage `json:"payload"`
	SHA256  string          `json:"sha256"`
}
type Receipt struct {
	ID              string `json:"id"`
	Digest          string `json:"sha256"`
	Engine          string `json:"engine_sha256"`
	Output          Output `json:"output"`
	Reproducibility string `json:"reproducibility"`
}
type Service struct {
	root, tenant, engine string
	token                [32]byte
	maxRecords           int
	maxBytes             int64
	mutex                sync.Mutex
	slots                chan struct{}
}

func digest(b []byte) string { h := sha256.Sum256(b); return hex.EncodeToString(h[:]) }
func NewService(root, tenant, token, engine string, maxRecords int, maxBytes int64) (*Service, error) {
	if !filepath.IsAbs(root) || !idPattern.MatchString(tenant) || len(token) < 32 || len(token) > 1024 || strings.IndexFunc(token, func(r rune) bool { return r < 33 || r > 126 }) != -1 || !hashPattern.MatchString(engine) || maxRecords < 1 || maxBytes < maxCapture {
		return nil, errors.New("invalid worker configuration")
	}
	if e := os.MkdirAll(root, 0700); e != nil {
		return nil, e
	}
	st, e := os.Lstat(root)
	if e != nil || !st.IsDir() || st.Mode().Perm() != 0700 {
		return nil, errors.New("archive directory must be private (0700)")
	}
	return &Service{root: root, tenant: tenant, engine: engine, token: sha256.Sum256([]byte(token)), maxRecords: maxRecords, maxBytes: maxBytes, slots: make(chan struct{}, 4)}, nil
}
func (s *Service) store(in Input, o Output) (Receipt, error) {
	random := make([]byte, 16)
	if _, e := rand.Read(random); e != nil {
		return Receipt{}, e
	}
	id := hex.EncodeToString(random)
	r := Record{1, id, s.tenant, "operator", s.engine, time.Now().UTC().Format(time.RFC3339Nano), in, o}
	payload, e := json.Marshal(r)
	if e != nil {
		return Receipt{}, e
	}
	d := digest(payload)
	b, e := json.Marshal(Sealed{payload, d})
	if e != nil {
		return Receipt{}, e
	}
	if len(b) > maxCapture {
		return Receipt{}, errQuota
	}
	s.mutex.Lock()
	defer s.mutex.Unlock()
	// Directory advisory lock serializes quota checks across local worker processes.
	lock, e := os.Open(s.root)
	if e != nil {
		return Receipt{}, e
	}
	defer lock.Close()
	deadline := time.Now().Add(2 * time.Second)
	for {
		e = syscall.Flock(int(lock.Fd()), syscall.LOCK_EX|syscall.LOCK_NB)
		if e == nil {
			break
		}
		if e != syscall.EWOULDBLOCK && e != syscall.EAGAIN {
			return Receipt{}, e
		}
		if time.Now().After(deadline) {
			return Receipt{}, errors.New("archive lock busy")
		}
		time.Sleep(10 * time.Millisecond)
	}
	defer syscall.Flock(int(lock.Fd()), syscall.LOCK_UN)
	entries, e := os.ReadDir(s.root)
	if e != nil {
		return Receipt{}, e
	}
	var size int64
	for _, entry := range entries {
		st, e := entry.Info()
		if e != nil || !st.Mode().IsRegular() || st.Mode().Perm() != 0600 {
			return Receipt{}, errIntegrity
		}
		size += st.Size()
	}
	if len(entries) >= s.maxRecords || size+int64(len(b)) > s.maxBytes {
		return Receipt{}, errQuota
	}
	f, e := os.CreateTemp(s.root, ".capture-")
	if e != nil {
		return Receipt{}, e
	}
	name := f.Name()
	defer os.Remove(name)
	_, e = f.Write(b)
	if e == nil {
		e = f.Sync()
	}
	closeErr := f.Close()
	if e != nil {
		return Receipt{}, e
	}
	if closeErr != nil {
		return Receipt{}, closeErr
	}
	if e = os.Link(name, filepath.Join(s.root, id+".json")); e != nil {
		return Receipt{}, e
	}
	if e = os.Remove(name); e != nil {
		return Receipt{}, e
	}
	dir, e := os.Open(s.root)
	if e != nil {
		return Receipt{}, e
	}
	e = dir.Sync()
	dir.Close()
	if e != nil {
		return Receipt{}, e
	}
	return Receipt{id, d, s.engine, o, "captured_inputs_and_output_only"}, nil
}
func (s *Service) load(id string) (Record, string, error) {
	if !captureID.MatchString(id) {
		return Record{}, "", errIntegrity
	}
	path := filepath.Join(s.root, id+".json")
	st, e := os.Lstat(path)
	if e != nil {
		return Record{}, "", e
	}
	if !st.Mode().IsRegular() || st.Mode().Perm() != 0600 || st.Size() > maxCapture {
		return Record{}, "", errIntegrity
	}
	f, e := os.Open(path)
	if e != nil {
		return Record{}, "", e
	}
	defer f.Close()
	b, e := io.ReadAll(io.LimitReader(f, maxCapture+1))
	if e != nil || len(b) > maxCapture {
		return Record{}, "", errIntegrity
	}
	var v Sealed
	if strictDecode(b, &v) != nil || digest(v.Payload) != v.SHA256 {
		return Record{}, "", errIntegrity
	}
	var r Record
	if strictDecode(v.Payload, &r) != nil || r.Schema != 1 || r.ID != id || r.Tenant != s.tenant || r.Engine != s.engine || r.Actor != "operator" {
		return Record{}, "", errIntegrity
	}
	return r, v.SHA256, nil
}
func (s *Service) replay(id string) (Receipt, bool, error) {
	r, d, e := s.load(id)
	if e != nil {
		return Receipt{}, false, e
	}
	o, e := Infer(r.Input)
	if e != nil {
		return Receipt{}, false, errIntegrity
	}
	a, e := json.Marshal(o)
	if e != nil {
		return Receipt{}, false, e
	}
	old, e := json.Marshal(r.Output)
	if e != nil {
		return Receipt{}, false, e
	}
	return Receipt{id, d, s.engine, o, "same_binary_offline_reexecution"}, bytes.Equal(a, old), nil
}
func respond(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}
func fail(w http.ResponseWriter, status int, msg string) {
	respond(w, status, map[string]string{"error": msg})
}

// Reject ambiguous JSON before decoding into numeric fields (null is not zero).
func checkJSON(d *json.Decoder, depth int) error {
	if depth > 16 {
		return errInput
	}
	t, e := d.Token()
	if e != nil {
		return e
	}
	if t == nil {
		return errInput
	}
	switch t {
	case json.Delim('{'):
		keys := map[string]bool{}
		for d.More() {
			k, e := d.Token()
			if e != nil {
				return e
			}
			key, ok := k.(string)
			if !ok || keys[key] || strings.ToLower(key) != key {
				return errInput
			}
			keys[key] = true
			if e = checkJSON(d, depth+1); e != nil {
				return e
			}
		}
		_, e = d.Token()
		return e
	case json.Delim('['):
		for d.More() {
			if e = checkJSON(d, depth+1); e != nil {
				return e
			}
		}
		_, e = d.Token()
		return e
	}
	return nil
}
func strictDecode(b []byte, target any) error {
	if !utf8.Valid(b) {
		return errInput
	}
	check := json.NewDecoder(bytes.NewReader(b))
	check.UseNumber()
	if checkJSON(check, 0) != nil {
		return errInput
	}
	if _, e := check.Token(); e != io.EOF {
		return errInput
	}
	d := json.NewDecoder(bytes.NewReader(b))
	d.DisallowUnknownFields()
	return d.Decode(target)
}
func decode(w http.ResponseWriter, r *http.Request, target any) int {
	r.Body = http.MaxBytesReader(w, r.Body, MaxBody)
	b, e := io.ReadAll(r.Body)
	if e != nil {
		var limit *http.MaxBytesError
		if errors.As(e, &limit) {
			return 413
		}
		return 400
	}
	if strictDecode(b, target) != nil {
		return 400
	}
	if _, ok := target.(*Input); ok {
		var fields struct {
			Series map[string]json.RawMessage `json:"series"`
			Fusion struct {
				Measurements []map[string]json.RawMessage `json:"measurements"`
			} `json:"fusion"`
		}
		if json.Unmarshal(b, &fields) != nil {
			return 400
		}
		if fields.Series != nil && fields.Series["value"] == nil {
			return 400
		}
		for _, m := range fields.Fusion.Measurements {
			if m["value"] == nil {
				return 400
			}
		}
	}
	return 0
}
func (s *Service) Handler() http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		w.Header().Set("X-Content-Type-Options", "nosniff")
		auth := r.Header.Get("Authorization")
		if len(r.Header.Values("Authorization")) != 1 || !strings.HasPrefix(auth, "Bearer ") || len(auth) > 1031 {
			fail(w, 401, "access denied")
			return
		}
		h := sha256.Sum256([]byte(strings.TrimPrefix(auth, "Bearer ")))
		if subtle.ConstantTimeCompare(h[:], s.token[:]) != 1 {
			fail(w, 401, "access denied")
			return
		}
		if len(r.Header.Values("X-SWP-Tenant")) != 1 || r.Header.Get("X-SWP-Tenant") != s.tenant {
			fail(w, 403, "access denied")
			return
		}
		select {
		case s.slots <- struct{}{}:
			defer func() { <-s.slots }()
		default:
			fail(w, 429, "worker busy")
			return
		}
		switch {
		case r.Method == "GET" && r.URL.Path == "/registry":
			respond(w, 200, map[string]any{"models": registry(), "engine_sha256": s.engine, "policy": "environmental descriptive and predictive analysis only"})
		case r.Method == "POST" && r.URL.Path == "/infer":
			var i Input
			if code := decode(w, r, &i); code != 0 {
				fail(w, code, "invalid input")
				return
			}
			m, e := route(i)
			if e != nil || i.Evaluation != nil {
				fail(w, 400, "unsupported model or input")
				return
			}
			i.Model = m
			o, e := Infer(i)
			if e != nil {
				fail(w, 400, "invalid model input")
				return
			}
			if i.Forecast != nil && o.Metrics["origin_unix"] > float64(time.Now().Unix()) {
				fail(w, 400, "forecast history ends in the future")
				return
			}
			receipt, e := s.store(i, o)
			if e != nil {
				if errors.Is(e, errQuota) {
					fail(w, 507, "capture quota exhausted")
				} else {
					fail(w, 503, "capture unavailable")
				}
				return
			}
			respond(w, 200, receipt)
		case r.Method == "POST" && strings.HasPrefix(r.URL.Path, "/evaluate/"):
			id := strings.TrimPrefix(r.URL.Path, "/evaluate/")
			if !captureID.MatchString(id) {
				fail(w, 400, "invalid capture ID")
				return
			}
			var obs Observation
			if code := decode(w, r, &obs); code != 0 {
				fail(w, code, "invalid input")
				return
			}
			prior, d, e := s.load(id)
			if e != nil {
				if errors.Is(e, os.ErrNotExist) {
					fail(w, 404, "capture not found")
				} else {
					fail(w, 409, "capture integrity or engine mismatch")
				}
				return
			}
			if prior.Input.Forecast == nil || prior.Output.Model != forecastModel || obs.Value == nil || obs.Unit != prior.Input.Forecast.Unit {
				fail(w, 400, "observation does not match forecast")
				return
			}
			t, e := timestamp(obs.TargetAt)
			m := prior.Output.Metrics
			if e != nil || t.Unix() != int64(m["target_unix"]) || t.After(time.Now()) {
				fail(w, 400, "observation time does not match forecast or is in the future")
				return
			}
			// Recompute the sealed forecast before trusting its metrics.
			verified, match, e := s.replay(id)
			if e != nil || !match || verified.Digest != d {
				fail(w, 409, "forecast mismatch")
				return
			}
			v := &ForecastEvaluation{ForecastID: id, ForecastDigest: d, TargetUnix: t.Unix(), Unit: obs.Unit, Actual: *obs.Value, Point: m["point"], Lower: m["lower"], Upper: m["upper"], Persistence: m["persistence_point"]}
			i := Input{Model: evaluationModel, Sources: []Source{obs.Source}, Evaluation: v}
			o, e := Infer(i)
			if e != nil {
				fail(w, 400, "invalid observation")
				return
			}
			receipt, e := s.store(i, o)
			if e != nil {
				if errors.Is(e, errQuota) {
					fail(w, 507, "capture quota exhausted")
				} else {
					fail(w, 503, "capture unavailable")
				}
				return
			}
			respond(w, 200, receipt)
		case r.Method == "POST" && strings.HasPrefix(r.URL.Path, "/replay/"):
			var empty struct{}
			if code := decode(w, r, &empty); code != 0 {
				fail(w, code, "invalid input")
				return
			}
			id := strings.TrimPrefix(r.URL.Path, "/replay/")
			if !captureID.MatchString(id) {
				fail(w, 400, "invalid capture ID")
				return
			}
			receipt, match, e := s.replay(id)
			if e != nil {
				if errors.Is(e, os.ErrNotExist) {
					fail(w, 404, "capture not found")
				} else {
					fail(w, 409, "capture integrity or engine mismatch")
				}
				return
			}
			respond(w, 200, map[string]any{"receipt": receipt, "match": match})
		default:
			fail(w, 404, "unsupported operation")
		}
	})
}
