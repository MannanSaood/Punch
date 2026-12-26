package main

import (
	"fmt"
	"log"
	"net/http"
	"time"

	"github.com/MannanSaood/punch/server/internal/config"
	"github.com/MannanSaood/punch/server/internal/signaling"
)

func main() {
	cfg := config.Load()

	rooms := signaling.NewRooms(signaling.RoomOptions{
		MaxRooms:   cfg.MaxSessions,
		TrustProxy: cfg.TrustProxy,
	})
	go rooms.Run()

	mux := http.NewServeMux()
	mux.HandleFunc("/v2/ws", rooms.HandleWebSocket)
	mux.HandleFunc("/health", handleHealth)

	addr := fmt.Sprintf(":%s", cfg.Port)
	log.Printf("Punch signalling server running on %s", addr)
	log.Printf("Max sessions: %d", cfg.MaxSessions)

	if err := newServer(addr, mux).ListenAndServe(); err != nil {
		log.Fatalf("Server failed: %v", err)
	}
}

// newServer bounds how long a client may take to send a request. WebSocket
// connections leave these limits behind once they are upgraded.
func newServer(addr string, handler http.Handler) *http.Server {
	return &http.Server{
		Addr:              addr,
		Handler:           handler,
		ReadHeaderTimeout: 5 * time.Second,
		ReadTimeout:       10 * time.Second,
		IdleTimeout:       60 * time.Second,
		MaxHeaderBytes:    16 * 1024,
	}
}

func handleHealth(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(http.StatusOK)
	fmt.Fprintln(w, `{"status":"ok","service":"punch-signalling"}`)
}
