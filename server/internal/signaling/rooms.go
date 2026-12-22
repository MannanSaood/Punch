package signaling

import (
	"crypto/rand"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"math/big"
	"net/http"
	"net/url"
	"sync"
	"time"

	"github.com/gorilla/websocket"
)

// Rooms is the rendezvous service. A host is given a slot (the four public
// digits of a code) and guests join it one at a time. The server only relays
// opaque data between the two: the secret half of the code is never sent here,
// and clients must not send it.

const (
	firstSlot = 1000
	slotCount = 9000

	maxRoomMessageBytes  = 16 * 1024
	maxMessagesPerGuest  = 64
	roomPeerBuffer       = 16
	defaultGuestLifetime = time.Minute
	defaultHostLifetime  = 24 * time.Hour
	defaultPingInterval  = 25 * time.Second
	defaultPongTimeout   = 70 * time.Second
	defaultHelloTimeout  = 10 * time.Second
	closeGracePeriod     = time.Second
	writeTimeout         = 10 * time.Second

	clientBurst         = 20
	clientPerMinute     = 20
	clientMaxConcurrent = 32
)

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

type roomMessage struct {
	Type    string `json:"type"`
	Slot    string `json:"slot,omitempty"`
	Payload string `json:"payload,omitempty"`
	Reason  string `json:"reason,omitempty"`
	// Guest numbers the guests of one room, so that what a host sends about a
	// guest who has just left can never reach the guest who follows.
	Guest uint64 `json:"guest,omitempty"`
}

// Stable reasons that clients match on.
const (
	reasonNoHost      = "no_host"
	reasonBusy        = "busy"
	reasonFull        = "server_full"
	reasonBadRequest  = "bad_request"
	reasonMessageCap  = "message_limit"
	reasonGuestExpiry = "guest_timeout"
	reasonHostExpiry  = "host_timeout"
)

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

// RoomOptions configures resource limits. Zero values select the defaults.
type RoomOptions struct {
	MaxRooms   int
	TrustProxy bool
}

type Rooms struct {
	mu             sync.Mutex
	rooms          map[string]*room
	maxRooms       int
	maxConnections int
	connections    int
	trustProxy     bool
	limiter        *clientLimiter

	guestLifetime time.Duration
	hostLifetime  time.Duration
	pingInterval  time.Duration
	pongTimeout   time.Duration
	helloTimeout  time.Duration
}

type room struct {
	host        *roomPeer
	guest       *roomPeer
	guestNumber uint64
	forwarded   int
}

type roomPeer struct {
	conn      *websocket.Conn
	send      chan []byte
	done      chan struct{}
	closeOnce sync.Once

	deadlineMu sync.Mutex
	closing    bool
}

func NewRooms(options RoomOptions) *Rooms {
	maxRooms := options.MaxRooms
	if maxRooms < 1 {
		maxRooms = 1000
	}
	maxRooms = min(maxRooms, slotCount)
	return &Rooms{
		rooms:          make(map[string]*room),
		maxRooms:       maxRooms,
		maxConnections: maxRooms * 2,
		trustProxy:     options.TrustProxy,
		limiter:        newClientLimiter(clientBurst, clientPerMinute, clientMaxConcurrent),
		guestLifetime:  defaultGuestLifetime,
		hostLifetime:   defaultHostLifetime,
		pingInterval:   defaultPingInterval,
		pongTimeout:    defaultPongTimeout,
		helloTimeout:   defaultHelloTimeout,
	}
}

// Run performs periodic housekeeping and never returns.
func (s *Rooms) Run() {
	for range time.Tick(time.Minute) {
		s.limiter.prune()
	}
}

func (s *Rooms) HandleWebSocket(w http.ResponseWriter, r *http.Request) {
	client := clientKey(r, s.trustProxy)
	if !s.limiter.acquire(client) {
		w.Header().Set("Retry-After", "60")
		http.Error(w, "too many connections from this address", http.StatusTooManyRequests)
		return
	}
	defer s.limiter.release(client)

	if !s.reserveConnection() {
		http.Error(w, "connection limit reached", http.StatusServiceUnavailable)
		return
	}
	defer s.releaseConnection()

	conn, err := upgrader.Upgrade(w, r, nil)
	if err != nil {
		return // Upgrade has already replied.
	}
	peer := &roomPeer{
		conn: conn,
		send: make(chan []byte, roomPeerBuffer),
		done: make(chan struct{}),
	}
	conn.SetReadLimit(maxRoomMessageBytes)
	written := make(chan struct{})
	go func() {
		defer close(written)
		peer.writePump(s.pingInterval)
	}()
	s.serve(peer)
	peer.close()
	<-written
	// Closing a socket that still has unread input resets it, and the reset can
	// destroy what was just sent, such as the reason for refusing a client. So
	// read until the client closes too, for at most closeGracePeriod.
	for {
		if _, _, err := conn.ReadMessage(); err != nil {
			break
		}
	}
	_ = conn.Close()
}

func (s *Rooms) serve(peer *roomPeer) {
	_ = peer.conn.SetReadDeadline(time.Now().Add(s.helloTimeout))
	var hello roomMessage
	if peer.conn.ReadJSON(&hello) != nil {
		return
	}
	extendDeadline := func() error { return peer.extendDeadline(s.pongTimeout) }
	peer.conn.SetPongHandler(func(string) error { return extendDeadline() })
	_ = extendDeadline()

	switch hello.Type {
	case "host":
		s.serveHost(peer)
	case "join":
		s.serveGuest(peer, hello.Slot)
	default:
		peer.fail(reasonBadRequest)
	}
}

func (s *Rooms) serveHost(peer *roomPeer) {
	slot, err := s.openRoom(peer)
	if err != nil {
		peer.fail(reasonFull)
		return
	}
	defer s.closeRoom(slot)
	expiry := time.AfterFunc(s.hostLifetime, func() { peer.fail(reasonHostExpiry) })
	defer expiry.Stop()

	for {
		var msg roomMessage
		if peer.conn.ReadJSON(&msg) != nil {
			return
		}
		switch msg.Type {
		case "data":
			s.forward(slot, peer, msg)
		case "next":
			// The host is finished with this guest and will take another.
			s.dismissGuest(slot, msg.Guest)
		default:
			peer.fail(reasonBadRequest)
			return
		}
	}
}

func (s *Rooms) serveGuest(peer *roomPeer, slot string) {
	if !validCode(slot) {
		peer.fail(reasonBadRequest)
		return
	}
	if reason := s.joinRoom(slot, peer); reason != "" {
		peer.fail(reason)
		return
	}
	defer s.leaveRoom(slot, peer)
	expiry := time.AfterFunc(s.guestLifetime, func() { peer.fail(reasonGuestExpiry) })
	defer expiry.Stop()

	for {
		var msg roomMessage
		if peer.conn.ReadJSON(&msg) != nil {
			return
		}
		if msg.Type != "data" {
			peer.fail(reasonBadRequest)
			return
		}
		s.forward(slot, peer, msg)
	}
}

// openRoom allocates an unused slot at random.
func (s *Rooms) openRoom(host *roomPeer) (string, error) {
	start, err := rand.Int(rand.Reader, big.NewInt(slotCount))
	if err != nil {
		return "", err
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if len(s.rooms) >= s.maxRooms {
		return "", errors.New("server full")
	}
	for offset := 0; offset < slotCount; offset++ {
		slot := fmt.Sprintf("%04d", firstSlot+(int(start.Int64())+offset)%slotCount)
		if _, taken := s.rooms[slot]; !taken {
			s.rooms[slot] = &room{host: host}
			host.write(roomMessage{Type: "hosting", Slot: slot})
			return slot, nil
		}
	}
	return "", errors.New("server full")
}

func (s *Rooms) closeRoom(slot string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if current := s.rooms[slot]; current != nil && current.guest != nil {
		current.guest.write(roomMessage{Type: "peer_left"})
		current.guest.finish()
	}
	delete(s.rooms, slot)
}

func (s *Rooms) joinRoom(slot string, guest *roomPeer) string {
	s.mu.Lock()
	defer s.mu.Unlock()
	current := s.rooms[slot]
	if current == nil {
		return reasonNoHost
	}
	if current.guest != nil {
		return reasonBusy
	}
	current.guest = guest
	current.guestNumber++
	current.forwarded = 0
	guest.write(roomMessage{Type: "joined"})
	current.host.write(roomMessage{Type: "guest", Guest: current.guestNumber})
	return ""
}

func (s *Rooms) leaveRoom(slot string, guest *roomPeer) {
	s.mu.Lock()
	defer s.mu.Unlock()
	// The host may already have dismissed this guest or left.
	if current := s.rooms[slot]; current != nil && current.guest == guest {
		current.guest = nil
		current.host.write(roomMessage{Type: "peer_left", Guest: current.guestNumber})
	}
}

func (s *Rooms) dismissGuest(slot string, number uint64) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if current := s.rooms[slot]; current != nil && current.guest != nil && current.guestNumber == number {
		current.guest.write(roomMessage{Type: "peer_left"})
		current.guest.finish()
		current.guest = nil
	}
}

// forward relays data. Data for a peer that has just left is discarded: the
// sender is told through peer_left.
func (s *Rooms) forward(slot string, sender *roomPeer, msg roomMessage) {
	s.mu.Lock()
	defer s.mu.Unlock()
	current := s.rooms[slot]
	if current == nil || current.guest == nil {
		return
	}
	target := current.host
	if sender == current.host {
		if msg.Guest != current.guestNumber {
			return
		}
		target = current.guest
	} else if sender != current.guest {
		return
	}
	// Pairing needs a handful of messages. The cap stops two cooperating
	// clients from using the server as a free data relay.
	current.forwarded++
	if current.forwarded > maxMessagesPerGuest {
		current.guest.fail(reasonMessageCap)
		return
	}
	target.write(roomMessage{Type: "data", Payload: msg.Payload, Guest: current.guestNumber})
}

func (s *Rooms) reserveConnection() bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.connections >= s.maxConnections {
		return false
	}
	s.connections++
	return true
}

func (s *Rooms) releaseConnection() {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.connections--
}

// writePump owns all writes to the connection. When it stops, the reader is
// given closeGracePeriod to see the client close as well. A nil message means
// "close once everything queued before it has been written".
func (p *roomPeer) writePump(pingInterval time.Duration) {
	defer p.beginClosing()
	ticker := time.NewTicker(pingInterval)
	defer ticker.Stop()
	for {
		select {
		case data := <-p.send:
			if !p.writeNow(data) {
				return
			}
		case <-ticker.C:
			_ = p.conn.SetWriteDeadline(time.Now().Add(writeTimeout))
			if p.conn.WriteMessage(websocket.PingMessage, nil) != nil {
				return
			}
		case <-p.done:
			// Deliver anything queued before the close, such as the reason.
			for {
				select {
				case data := <-p.send:
					if !p.writeNow(data) {
						return
					}
				default:
					p.writeNow(nil)
					return
				}
			}
		}
	}
}

// writeNow reports whether the connection can still be written to.
func (p *roomPeer) writeNow(data []byte) bool {
	_ = p.conn.SetWriteDeadline(time.Now().Add(writeTimeout))
	if data == nil {
		_ = p.conn.WriteMessage(websocket.CloseMessage,
			websocket.FormatCloseMessage(websocket.CloseNormalClosure, ""))
		return false
	}
	return p.conn.WriteMessage(websocket.TextMessage, data) == nil
}

func (p *roomPeer) extendDeadline(timeout time.Duration) error {
	p.deadlineMu.Lock()
	defer p.deadlineMu.Unlock()
	if p.closing {
		return nil
	}
	return p.conn.SetReadDeadline(time.Now().Add(timeout))
}

func (p *roomPeer) beginClosing() {
	p.deadlineMu.Lock()
	defer p.deadlineMu.Unlock()
	p.closing = true
	_ = p.conn.SetReadDeadline(time.Now().Add(closeGracePeriod))
}

// close asks writePump to flush what is queued and then close.
func (p *roomPeer) close() {
	p.closeOnce.Do(func() { close(p.done) })
}

func (p *roomPeer) write(msg roomMessage) {
	data, err := json.Marshal(msg)
	if err != nil {
		log.Printf("Failed to marshal message: %v", err)
		return
	}
	p.enqueue(data)
}

func (p *roomPeer) enqueue(data []byte) {
	select {
	case p.send <- data:
	default:
		// Dropping one message would corrupt the exchange, so drop the peer.
		p.close()
	}
}

func (p *roomPeer) finish() { p.enqueue(nil) }

func (p *roomPeer) fail(reason string) {
	p.write(roomMessage{Type: "error", Reason: reason})
	p.finish()
}
