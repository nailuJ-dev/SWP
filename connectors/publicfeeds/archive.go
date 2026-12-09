package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"time"
)

// Archive is local to the customer cell. A receipt records an acknowledged
// HTTP batch, not a provider cursor or an exactly-once transaction.
type Archive struct {
	path   string
	locked bool
}

var cellID = regexp.MustCompile(`^[A-Za-z0-9_.-]{1,100}$`)

func privateDir(path string) error {
	if err := os.Mkdir(path, 0700); err != nil && !os.IsExist(err) {
		return err
	}
	st, err := os.Lstat(path)
	if err != nil || !st.IsDir() || st.Mode().Perm()&0077 != 0 {
		return errors.New("archive directory must be private and not a symlink")
	}
	return nil
}
func syncDir(path string) error {
	d, e := os.Open(path)
	if e != nil {
		return e
	}
	defer d.Close()
	return d.Sync()
}
func readPrivate(path string, limit int64) ([]byte, error) {
	st, e := os.Lstat(path)
	if e != nil {
		return nil, e
	}
	if !st.Mode().IsRegular() || st.Mode().Perm()&0077 != 0 || st.Size() > limit {
		return nil, errors.New("invalid archive file")
	}
	f, e := os.Open(path)
	if e != nil {
		return nil, e
	}
	defer f.Close()
	b, e := io.ReadAll(io.LimitReader(f, limit+1))
	if e != nil || int64(len(b)) > limit {
		return nil, errors.New("archive read limit")
	}
	return b, nil
}

// Publish without replacing an existing file, then fsync the containing directory.
func immutableFile(path string, data []byte) error {
	old, e := readPrivate(path, int64(len(data)))
	if e == nil {
		if !bytes.Equal(old, data) {
			return errors.New("archive integrity mismatch")
		}
		return nil
	}
	if !os.IsNotExist(e) {
		return e
	}
	f, e := os.CreateTemp(filepath.Dir(path), ".pending-")
	if e != nil {
		return e
	}
	defer os.Remove(f.Name())
	defer f.Close()
	if _, e = f.Write(data); e != nil {
		return e
	}
	if e = f.Sync(); e != nil {
		return e
	}
	if e = f.Close(); e != nil {
		return e
	}
	if e = os.Link(f.Name(), path); e != nil {
		return e
	}
	return syncDir(filepath.Dir(path))
}
func openArchive(root, cell, base, feed string, raw []byte) (*Archive, error) {
	if !cellID.MatchString(cell) || len(raw) > maxBytes {
		return nil, errors.New("invalid cell identity or payload")
	}
	if _, ok := feeds[feed]; !ok {
		return nil, errors.New("unknown feed")
	}
	if e := privateDir(root); e != nil {
		return nil, e
	}
	identity, _ := json.Marshal([]string{"swp-feed-archive-v1", cell, base, feed})
	scope := filepath.Join(root, fmt.Sprintf("%x", sha256.Sum256(identity)))
	if e := privateDir(scope); e != nil {
		return nil, e
	}
	if e := syncDir(root); e != nil {
		return nil, e
	}
	dir := filepath.Join(scope, fmt.Sprintf("%x", sha256.Sum256(raw)))
	if e := privateDir(dir); e != nil {
		return nil, e
	}
	if e := syncDir(scope); e != nil {
		return nil, e
	}
	lock, e := os.OpenFile(filepath.Join(dir, "lock"), os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if e != nil {
		return nil, errors.New("archive locked; check running process before manual recovery")
	}
	lock.Close()
	a := &Archive{dir, true}
	if e := immutableFile(filepath.Join(dir, "response.json"), raw); e != nil {
		a.close()
		return nil, e
	}
	// First-capture receipt, no credentials. Raw bytes are preserved even if parsing fails.
	receipt := filepath.Join(dir, "capture.json")
	if _, e := os.Lstat(receipt); os.IsNotExist(e) {
		meta, _ := json.Marshal(map[string]string{"schema": "swp-feed-archive-v1", "cell": cell, "feed": feed, "sha256": fmt.Sprintf("%x", sha256.Sum256(raw)), "captured_at": time.Now().UTC().Format(time.RFC3339Nano)})
		if e = immutableFile(receipt, meta); e != nil {
			a.close()
			return nil, e
		}
	} else if e != nil {
		a.close()
		return nil, e
	} else {
		rawMeta, err := readPrivate(receipt, 4096)
		var meta map[string]string
		if err != nil || json.Unmarshal(rawMeta, &meta) != nil || meta["schema"] != "swp-feed-archive-v1" || meta["cell"] != cell || meta["feed"] != feed || meta["sha256"] != fmt.Sprintf("%x", sha256.Sum256(raw)) {
			a.close()
			return nil, errors.New("capture receipt integrity mismatch")
		}
		if _, err = time.Parse(time.RFC3339Nano, meta["captured_at"]); err != nil {
			a.close()
			return nil, errors.New("invalid capture receipt time")
		}
	}
	return a, nil
}
func (a *Archive) close() {
	if a != nil && a.locked {
		_ = os.Remove(filepath.Join(a.path, "lock"))
		a.locked = false
	}
}
func (a *Archive) deliver(batches []Batch, send func(Batch) error) error {
	for _, b := range batches {
		for start := 0; start < len(b.Data.Features); start += 100 {
			end := start + 100
			if end > len(b.Data.Features) {
				end = len(b.Data.Features)
			}
			part := b
			part.Data.Features = b.Data.Features[start:end]
			encoded, e := json.Marshal(part)
			if e != nil {
				return e
			}
			digest := fmt.Sprintf("%x", sha256.Sum256(encoded))
			if e = immutableFile(filepath.Join(a.path, "batch-"+digest+".json"), encoded); e != nil {
				return e
			}
			receipt := filepath.Join(a.path, "ack-"+digest)
			expected := []byte(digest + "\n")
			old, e := readPrivate(receipt, int64(len(expected)))
			if e == nil {
				if !bytes.Equal(old, expected) {
					return errors.New("invalid checkpoint")
				}
				continue
			}
			if !os.IsNotExist(e) {
				return e
			}
			if e = send(part); e != nil {
				return e
			}
			if e = immutableFile(receipt, expected); e != nil {
				return e
			}
		}
	}
	return nil
}
