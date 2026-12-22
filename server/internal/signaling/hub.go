package signaling

import (
	"encoding/json"
	"log"
	"net/http"
	"net/url"
	"sync"
	"time"

	"github.com/gorilla/websocket"
)

const (
	handshakeTimeout = 5 * time.Minute
	writeTimeout     = 10 * time.Second
	readTimeout      = 5 * time.Minute
	maxMessageBytes  = 64 * 1024
)

// MessageType defines the type of signalling message.
type MessageType string

const (
	MsgRegister  MessageType = "register" // peer registers with a token code
	MsgWaiting   MessageType = "waiting"  // server tells peer to wait
	MsgMatched   MessageType = "matched"  // server tells peers they found each other
	MsgEndpoint  MessageType = "endpoint" // peer shares its STUN-derived public endpoint
	MsgRelay     MessageType = "relay"    // fallback: relay a packet to the other peer
	MsgHandshake MessageType = "handshake"
	MsgPublicKey MessageType = "publickey"
	MsgTransfer  MessageType = "transfer"
	MsgForward   MessageType = "forward"
	MsgShell     MessageType = "shell" // direct connection established, server exits
	MsgPipe      MessageType = "pipe"  // pipe session handshake
	MsgError     MessageType = "error" // something went wrong
)

// Message is the envelope for all signalling communication.
type Message struct {
	Type    MessageType     `json:"type"`
	Code    string          `json:"code,omitempty"`
	Payload json.RawMessage `json:"payload,omitempty"`
}

// Endpoint holds a peer's STUN-derived public address.
type Endpoint struct {
	IP   string `json:"ip"`
	Port int    `json:"port"`
}

// Session represents two peers trying to connect.
type Session struct {
	Code      string
	PeerA     *Peer
	PeerB     *Peer
	CreatedAt time.Time
}

// Peer represents a connected WebSocket client.
type Peer struct {
	conn           *websocket.Conn
	send           chan []byte
	done           chan struct{}
	closeOnce      sync.Once
	registeredCode string
}

// Hub manages all active sessions.
// It is the only stateful component in the server.
// All state is in-memory and discarded after handshake.
type Hub struct {
	mu             sync.RWMutex
	sessions       map[string]*Session // code -> session
	maxSessions    int
	maxConnections int
	connections    int
	relayEnabled   bool
}

var upgrader = websocket.Upgrader{
	CheckOrigin: func(r *http.Request) bool {
		origin := r.Header.Get("Origin")
		if origin == "" {
			return true // Native Punch clients do not send a browser Origin.
		}
		parsed, err := url.Parse(origin)
		return err == nil && parsed.Host == r.Host
	},
}

// NewHub creates a new Hub.
func NewHub() *Hub {
	return NewHubWithOptions(1000, true)
}

// NewHubWithOptions creates a Hub with explicit resource and relay policy.
func NewHubWithOptions(maxSessions int, relayEnabled bool) *Hub {
	if maxSessions < 1 {
		maxSessions = 1
	}
	if maxSessions > 100000 {
		maxSessions = 100000
	}
	return &Hub{
		sessions:       make(map[string]*Session),
		maxSessions:    maxSessions,
		maxConnections: maxSessions * 2,
		relayEnabled:   relayEnabled,
	}
}

// Run starts background cleanup of timed-out sessions.
func (h *Hub) Run() {
	ticker := time.NewTicker(30 * time.Second)
	defer ticker.Stop()

	for range ticker.C {
		h.cleanupExpiredSessions()
	}
}

// HandleWebSocket upgrades the connection and starts the peer lifecycle.
func (h *Hub) HandleWebSocket(w http.ResponseWriter, r *http.Request) {
	h.mu.Lock()
	if h.connections >= h.maxConnections {
		h.mu.Unlock()
		http.Error(w, "connection limit reached", http.StatusServiceUnavailable)
		return
	}
	h.connections++
	h.mu.Unlock()

	conn, err := upgrader.Upgrade(w, r, nil)
	if err != nil {
		h.releaseConnection()
		log.Printf("WebSocket upgrade failed: %v", err)
		return
	}

	peer := &Peer{
		conn: conn,
		send: make(chan []byte, 64),
		done: make(chan struct{}),
	}
	conn.SetReadLimit(maxMessageBytes)

	go peer.writePump()
	peer.readPump(h)
	h.releaseConnection()
}

func (h *Hub) releaseConnection() {
	h.mu.Lock()
	h.connections--
	h.mu.Unlock()
}

// readPump handles incoming messages from a peer.
func (p *Peer) readPump(h *Hub) {
	defer func() {
		h.removePeer(p)
		p.close()
	}()

	for {
		p.conn.SetReadDeadline(time.Now().Add(readTimeout))
		_, raw, err := p.conn.ReadMessage()
		if err != nil {
			return
		}

		var msg Message
		if err := json.Unmarshal(raw, &msg); err != nil {
			p.sendError("invalid message format")
			continue
		}

		h.handleMessage(p, msg)
	}
}

// writePump sends queued messages to the WebSocket connection.
func (p *Peer) writePump() {
	defer p.close()
	for {
		select {
		case data := <-p.send:
			p.conn.SetWriteDeadline(time.Now().Add(writeTimeout))
			if err := p.conn.WriteMessage(websocket.TextMessage, data); err != nil {
				return
			}
		case <-p.done:
			return
		}
	}
}

func (p *Peer) close() {
	p.closeOnce.Do(func() {
		if p.done != nil {
			close(p.done)
		}
		if p.conn != nil {
			_ = p.conn.Close()
		}
	})
}

// handleMessage routes incoming messages to the correct handler.
func (h *Hub) handleMessage(p *Peer, msg Message) {
	switch msg.Type {

	case MsgRegister:
		// Peer is registering with a token code.
		// Either creates a new session (first peer) or completes one (second peer).
		h.handleRegister(p, msg.Code)

	case MsgPublicKey:
		h.handleEndpoint(p, msg)

	case MsgTransfer:
		h.handleEndpoint(p, msg)

	case MsgForward:
		h.handleEndpoint(p, msg)

	case MsgShell:
		h.handleEndpoint(p, msg)

	case MsgPipe:
		h.handleEndpoint(p, msg)

	case MsgEndpoint:
		// Peer is sharing its STUN endpoint.
		// Forward it to the other peer in the session.
		h.handleEndpoint(p, msg)

	case MsgHandshake:
		// Direct connection established between peers.
		// Server's job is done — destroy the session.
		h.handleHandshakeComplete(p)

	case MsgRelay:
		// Direct connection failed — forward encrypted bytes to other peer.
		if !h.relayEnabled {
			p.sendError("relay disabled")
			return
		}
		h.handleEndpoint(p, msg)

	default:
		// Server-reserved and unnegotiated messages must not be peer-spoofed.
		p.sendError("unsupported message type")
	}
}

// handleRegister processes a peer registering with a token code.
func (h *Hub) handleRegister(p *Peer, code string) {
	if !validCode(code) {
		p.sendError("code must contain exactly four digits")
		return
	}

	h.mu.Lock()
	defer h.mu.Unlock()

	if p.registeredCode != "" {
		p.sendError("peer already registered")
		return
	}

	session, exists := h.sessions[code]

	if !exists {
		if len(h.sessions) >= h.maxSessions {
			p.sendError("server session limit reached")
			return
		}
		// First peer — create session and wait.
		h.sessions[code] = &Session{
			Code:      code,
			PeerA:     p,
			CreatedAt: time.Now(),
		}
		p.registeredCode = code
		p.sendMsg(Message{Type: MsgWaiting, Code: code})
		log.Printf("Session created")
		return
	}

	if session.PeerB != nil {
		// Session already has two peers — reject.
		p.sendError("session full")
		return
	}

	// Second peer — complete the session and notify both.
	session.PeerB = p
	p.registeredCode = code

	matched, _ := json.Marshal(map[string]string{"code": code, "role": "initiator"})
	session.PeerA.sendMsg(Message{Type: MsgMatched, Code: code, Payload: matched})

	matched2, _ := json.Marshal(map[string]string{"code": code, "role": "receiver"})
	session.PeerB.sendMsg(Message{Type: MsgMatched, Code: code, Payload: matched2})

	log.Printf("Session matched — both peers connected")
}

func validCode(code string) bool {
	if len(code) != 4 {
		return false
	}
	for _, b := range []byte(code) {
		if b < '0' || b > '9' {
			return false
		}
	}
	return true
}

// handleEndpoint forwards a peer's STUN endpoint to its matched peer.
func (h *Hub) handleEndpoint(sender *Peer, msg Message) {
	h.mu.RLock()
	defer h.mu.RUnlock()

	other := h.getOtherPeer(sender, msg.Code)
	if other == nil {
		sender.sendError("peer not found")
		return
	}

	// Forward the endpoint to the other peer.
	// This is the only thing the server learns about the peers:
	// their public IP/port, temporarily, for hole punching only.
	other.sendMsg(msg)
}

// handleHandshakeComplete destroys the session — server's job is done.
func (h *Hub) handleHandshakeComplete(p *Peer) {
	h.mu.Lock()
	defer h.mu.Unlock()

	for code, session := range h.sessions {
		if session.PeerA == p || session.PeerB == p {
			delete(h.sessions, code)
			log.Printf("Session complete — server exiting session")
			if session.PeerA != nil {
				session.PeerA.registeredCode = ""
			}
			if session.PeerB != nil {
				session.PeerB.registeredCode = ""
			}
			return
		}
	}
}

// removePeer cleans up any session involving this peer.
func (h *Hub) removePeer(p *Peer) {
	h.mu.Lock()
	defer h.mu.Unlock()

	for code, session := range h.sessions {
		if session.PeerA == p || session.PeerB == p {
			// Notify the other peer if they're still connected.
			other := session.PeerA
			if other == p {
				other = session.PeerB
			}
			if other != nil {
				other.sendError("peer disconnected")
			}
			delete(h.sessions, code)
			log.Printf("Session removed — peer disconnected")
		}
	}
	p.registeredCode = ""
}

// getOtherPeer returns the other peer in the same session.
func (h *Hub) getOtherPeer(p *Peer, code string) *Peer {
	session, exists := h.sessions[code]
	if !exists {
		return nil
	}
	if session.PeerA == p {
		return session.PeerB
	}
	if session.PeerB == p {
		return session.PeerA
	}
	return nil
}

// cleanupExpiredSessions removes sessions that exceeded the handshake timeout.
func (h *Hub) cleanupExpiredSessions() {
	h.mu.Lock()
	defer h.mu.Unlock()

	now := time.Now()
	for code, session := range h.sessions {
		if session.PeerB != nil && now.Sub(session.CreatedAt) > handshakeTimeout || session.PeerB == nil && now.Sub(session.CreatedAt) > 2*time.Minute {
			log.Printf("Session expired — cleaning up")
			if session.PeerA != nil {
				session.PeerA.sendError("session timeout")
				session.PeerA.registeredCode = ""
				session.PeerA.close()
			}
			if session.PeerB != nil {
				session.PeerB.sendError("session timeout")
				session.PeerB.registeredCode = ""
				session.PeerB.close()
			}
			delete(h.sessions, code)
		}
	}
}

// sendMsg sends a structured message to the peer.
func (p *Peer) sendMsg(msg Message) {
	data, err := json.Marshal(msg)
	if err != nil {
		log.Printf("Failed to marshal message: %v", err)
		return
	}
	select {
	case p.send <- data:
	case <-p.done:
	default:
		log.Printf("Peer send buffer full — dropping message")
	}
}

// sendError sends an error message to the peer.
func (p *Peer) sendError(reason string) {
	payload, _ := json.Marshal(map[string]string{"reason": reason})
	p.sendMsg(Message{Type: MsgError, Payload: payload})
}
