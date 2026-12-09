package main

import (
	"crypto/sha256"
	"encoding/hex"
	"io"
	"log"
	"net/http"
	"os"
	"time"
)

func main() {
	p, e := os.Executable()
	if e != nil {
		log.Fatal("cannot locate executable")
	}
	f, e := os.Open(p)
	if e != nil {
		log.Fatal("cannot fingerprint executable")
	}
	h := sha256.New()
	_, e = io.Copy(h, f)
	f.Close()
	if e != nil {
		log.Fatal("cannot fingerprint executable")
	}
	s, e := NewService(os.Getenv("SWP_MODEL_ARCHIVE"), os.Getenv("SWP_CELL_TENANT"), os.Getenv("SWP_MODEL_TOKEN"), hex.EncodeToString(h.Sum(nil)), 1024, 128<<20)
	if e != nil {
		log.Fatal("invalid model worker configuration")
	}
	server := &http.Server{Addr: "127.0.0.1:8091", Handler: s.Handler(), ReadHeaderTimeout: 3 * time.Second, ReadTimeout: 10 * time.Second, WriteTimeout: 15 * time.Second, IdleTimeout: 15 * time.Second, MaxHeaderBytes: 8192}
	log.Fatal(server.ListenAndServe())
}
