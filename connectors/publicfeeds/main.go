// A separate, opt-in ingestion worker. No customer data is sent to public providers.
package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"log"
	"math"
	"net/http"
	"net/url"
	"os"
	"sort"
	"strings"
	"time"
)

const maxBytes = 8 << 20
const maxRecords = 10000

var feeds = map[string]string{"usgs": "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/all_day.geojson", "eonet": "https://eonet.gsfc.nasa.gov/api/v3/events?status=open&days=30"}

type Geometry struct {
	Type        string    `json:"type"`
	Coordinates []float64 `json:"coordinates"`
}

// Decode coordinates as pointers so a JSON null never becomes a valid zero.
func decodeCoordinates(raw []byte) ([]float64, error) {
	var values []*float64
	if err := json.Unmarshal(raw, &values); err != nil {
		return nil, err
	}
	if len(values) < 2 || len(values) > 3 {
		return nil, errors.New("invalid coordinate count")
	}
	out := make([]float64, len(values))
	for i, v := range values {
		if v == nil || math.IsNaN(*v) || math.IsInf(*v, 0) {
			return nil, errors.New("invalid coordinate")
		}
		out[i] = *v
	}
	return out, nil
}
func (g *Geometry) UnmarshalJSON(raw []byte) error {
	var wire struct {
		Type        string          `json:"type"`
		Coordinates json.RawMessage `json:"coordinates"`
	}
	if err := json.Unmarshal(raw, &wire); err != nil {
		return err
	}
	values, err := decodeCoordinates(wire.Coordinates)
	if err != nil {
		return err
	}
	g.Type = wire.Type
	g.Coordinates = values
	return nil
}

type Feature struct {
	Type       string         `json:"type"`
	ID         string         `json:"id"`
	Geometry   Geometry       `json:"geometry"`
	Properties map[string]any `json:"properties"`
}
type Collection struct {
	Type     string    `json:"type"`
	Features []Feature `json:"features"`
}
type Batch struct {
	SourceID   string     `json:"source_id"`
	ObservedAt string     `json:"observed_at"`
	Data       Collection `json:"data"`
}

func point(coords []float64) bool {
	return len(coords) >= 2 && len(coords) <= 3 && !math.IsNaN(coords[0]) && !math.IsNaN(coords[1]) && math.Abs(coords[0]) <= 180 && math.Abs(coords[1]) <= 90
}
func normalize(name string, raw []byte) ([]Batch, int, error) {
	if len(raw) > maxBytes {
		return nil, 0, errors.New("payload too large")
	}
	groups := map[string][]Feature{}
	seen := map[string]bool{}
	skipped := 0
	count := 0
	add := func(id string, at time.Time, coords []float64, props map[string]any) error {
		if strings.TrimSpace(id) == "" || len(id) > 512 || strings.ContainsRune(id, 0) || at.IsZero() || at.Year() < 1900 || at.Year() > 9999 || !point(coords) {
			return errors.New("invalid feature")
		}
		count++
		if count > maxRecords {
			return errors.New("record limit")
		}
		key := at.UTC().Format(time.RFC3339Nano)
		if seen[id] {
			return errors.New("duplicate feature id")
		}
		seen[id] = true
		props["provider"] = name
		props["source_timestamp"] = key // Raw hash is captured in the pull receipt, not the feature, so a changing feed does not rewrite unchanged observations.
		groups[key] = append(groups[key], Feature{"Feature", id, Geometry{"Point", coords[:2]}, props})
		return nil
	}
	switch name {
	case "usgs":
		var doc Collection
		if e := json.Unmarshal(raw, &doc); e != nil || doc.Type != "FeatureCollection" || doc.Features == nil {
			return nil, 0, errors.New("invalid USGS collection")
		}
		for _, f := range doc.Features {
			if f.Type != "Feature" || f.Geometry.Type != "Point" || !point(f.Geometry.Coordinates) {
				return nil, 0, errors.New("invalid USGS geometry")
			}
			v, ok := f.Properties["time"].(float64)
			if !ok || math.Trunc(v) != v || v < -2208988800000 || v > 253402300799999 {
				return nil, 0, errors.New("invalid USGS time")
			}
			p := map[string]any{"entity_type": "earthquake_observation", "magnitude": f.Properties["mag"], "place": f.Properties["place"], "provider_updated": f.Properties["updated"]}
			if len(f.Geometry.Coordinates) == 3 {
				p["depth_km"] = f.Geometry.Coordinates[2]
			}
			if e := add(f.ID, time.UnixMilli(int64(v)), f.Geometry.Coordinates, p); e != nil {
				return nil, 0, e
			}
		}
	case "eonet":
		var doc struct {
			Events []struct {
				ID       string `json:"id"`
				Title    string `json:"title"`
				Geometry []struct {
					Date        string          `json:"date"`
					Type        string          `json:"type"`
					Coordinates json.RawMessage `json:"coordinates"`
				} `json:"geometry"`
			} `json:"events"`
		}
		if e := json.Unmarshal(raw, &doc); e != nil || doc.Events == nil {
			return nil, 0, errors.New("invalid EONET events")
		}
		for _, ev := range doc.Events {
			for _, g := range ev.Geometry {
				if g.Type != "Point" {
					skipped++
					continue
				}
				c, coordErr := decodeCoordinates(g.Coordinates)
				at, e := time.Parse(time.RFC3339Nano, g.Date)
				if e != nil || coordErr != nil || strings.TrimSpace(ev.ID) == "" {
					return nil, 0, errors.New("invalid EONET point")
				}
				if e = add(ev.ID+"@"+at.UTC().Format(time.RFC3339Nano), at, c, map[string]any{"entity_type": "natural_event_observation", "title": ev.Title, "event_id": ev.ID}); e != nil {
					return nil, 0, e
				}
			}
		}
	default:
		return nil, 0, errors.New("unknown feed")
	}
	keys := make([]string, 0, len(groups))
	for k := range groups {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	out := make([]Batch, 0, len(keys))
	for _, k := range keys {
		f := groups[k]
		sort.Slice(f, func(i, j int) bool { return f[i].ID < f[j].ID })
		out = append(out, Batch{"public-" + name, k, Collection{"FeatureCollection", f}})
	}
	return out, skipped, nil
}
func newClient() *http.Client {
	return &http.Client{Timeout: 20 * time.Second, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }, Transport: &http.Transport{DisableCompression: true, MaxIdleConns: 2, MaxConnsPerHost: 2, ResponseHeaderTimeout: 10 * time.Second, TLSHandshakeTimeout: 5 * time.Second}}
}
func fetch(ctx context.Context, c *http.Client, endpoint string) ([]byte, error) {
	req, e := http.NewRequestWithContext(ctx, http.MethodGet, endpoint, nil)
	if e != nil {
		return nil, e
	}
	req.Header.Set("Accept", "application/json, application/geo+json")
	req.Header.Set("User-Agent", "SWP-publicfeeds/0.6.0")
	r, e := c.Do(req)
	if e != nil {
		return nil, errors.New("provider request failed")
	}
	defer r.Body.Close()
	if r.StatusCode != 200 {
		return nil, fmt.Errorf("provider HTTP %d", r.StatusCode)
	}
	raw, e := io.ReadAll(io.LimitReader(r.Body, maxBytes+1))
	if e != nil || len(raw) > maxBytes {
		return nil, errors.New("provider response exceeds limit or read failed")
	}
	return raw, nil
}
func push(ctx context.Context, c *http.Client, base, token, name string, batches []Batch) error {
	return pushArchived(ctx, c, base, token, name, batches, nil)
}
func pushArchived(ctx context.Context, c *http.Client, base, token, name string, batches []Batch, archive *Archive) error {
	if token == "" {
		return errors.New("ingestion token required")
	}
	send := func(path string, data any) error {
		raw, e := json.Marshal(data)
		if e != nil {
			return e
		}
		if len(raw) > 2<<20 {
			return errors.New("batch exceeds API limit")
		}
		r, e := http.NewRequestWithContext(ctx, "POST", strings.TrimRight(base, "/")+path, bytes.NewReader(raw))
		if e != nil {
			return e
		}
		r.Header.Set("Content-Type", "application/json")
		r.Header.Set("Authorization", "Bearer "+token)
		res, e := c.Do(r)
		if e != nil {
			return errors.New("ingestion request failed")
		}
		defer res.Body.Close()
		if res.StatusCode < 200 || res.StatusCode >= 300 {
			return fmt.Errorf("ingestion HTTP %d", res.StatusCode)
		}
		_, e = io.Copy(io.Discard, io.LimitReader(res.Body, 1<<20))
		return e
	}
	if e := send("/api/v1/sources", map[string]string{"id": "public-" + name, "name": name, "kind": "public-observations", "classification": "public"}); e != nil {
		return e
	}
	if archive != nil {
		return archive.deliver(batches, func(b Batch) error { return send("/api/v1/ingest/geojson", b) })
	}
	for _, b := range batches {
		for start := 0; start < len(b.Data.Features); start += 100 {
			end := start + 100
			if end > len(b.Data.Features) {
				end = len(b.Data.Features)
			}
			part := b
			part.Data.Features = b.Data.Features[start:end]
			if e := send("/api/v1/ingest/geojson", part); e != nil {
				return e
			}
		}
	}
	return nil
}
func run() error {
	name := flag.String("feed", "", "usgs or eonet")
	file := flag.String("file", "", "offline provider fixture; no public network")
	pull := flag.Bool("allow-public-pull", false, "explicitly authorize public internet access")
	base := flag.String("api", "", "customer API base URL (HTTPS or loopback HTTP)")
	archiveDir := flag.String("archive-dir", "", "private local archive directory; required for live pulls")
	cell := flag.String("cell", os.Getenv("SWP_CELL_TENANT"), "customer cell identity for archive isolation")
	flag.Parse()
	endpoint, ok := feeds[*name]
	if !ok {
		return errors.New("select a known feed")
	}
	u, e := url.Parse(*base)
	if e != nil || u.Host == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" || u.Path != "" && u.Path != "/" || !(u.Scheme == "https" || u.Scheme == "http" && (u.Hostname() == "127.0.0.1" || u.Hostname() == "localhost")) {
		return errors.New("invalid customer API URL")
	}
	token := os.Getenv("SWP_INGEST_TOKEN")
	if token == "" {
		return errors.New("SWP_INGEST_TOKEN required")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Minute)
	defer cancel()
	client := newClient()
	defer client.CloseIdleConnections()
	var raw []byte
	if *file != "" {
		f, e := os.Open(*file)
		if e != nil {
			return errors.New("cannot open fixture")
		}
		defer f.Close()
		raw, e = io.ReadAll(io.LimitReader(f, maxBytes+1))
		if e != nil || len(raw) > maxBytes {
			return errors.New("invalid fixture size")
		}
	} else {
		if !*pull || *archiveDir == "" {
			return errors.New("public pull requires explicit opt-in and private archive directory")
		}
		raw, e = fetch(ctx, client, endpoint)
		if e != nil {
			return e
		}
	}
	var archive *Archive
	if *archiveDir != "" {
		archive, e = openArchive(*archiveDir, *cell, strings.TrimRight(*base, "/"), *name, raw)
		if e != nil {
			return e
		}
		defer archive.close()
	}
	b, s, e := normalize(*name, raw)
	if e != nil {
		return e
	}
	log.Printf("feed=%s sha256=%x batches=%d skipped_nonpoint=%d", *name, sha256.Sum256(raw), len(b), s)
	return pushArchived(ctx, client, *base, token, *name, b, archive)
}
func main() {
	if e := run(); e != nil {
		log.Fatal(e)
	}
}
