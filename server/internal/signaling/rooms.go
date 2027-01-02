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
	"slices"
	"sync"
	"time"

	"github.com/gorilla/websocket"
)

// Rooms is the rendezvous service. A host is given a slot (the four public
// digits of a code) and guests join it one at a time; a few more can wait for
// their turn. The server only relays
// opaque data between the two: the secret half of the code is never sent here,
// and clients must not send it.
//
// A paired device that wants to be reachable chooses its names itself, one for
// each device that may call it. They are as long as a key, so only the other
// device can know one. To the server they mean nothing.

const (
	firstSlot = 1000
	slotCount = 9000

	boxLength = 64 // Hexadecimal digits
	maxBoxes  = 64

	maxRoomMessageBytes = 16 * 1024
	maxMessagesPerGuest = 64
	// Guests of a code for several people who wait behind the one that the host
	// is busy with. That takes a second or two for each of them.
	maxWaitingGuests = 16
	roomPeerBuffer   = 16
	// A guest that sends faster than the host reads loses its place. Otherwise
	// one guest could fill the buffer, which costs the host its connection.
	maxUnreadFromGuest   = 8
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
	// Boxes are the names a paired device can be called by, or asks about.
	Boxes []string `json:"boxes,omitempty"`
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

func validBox(name string) bool {
	if len(name) != boxLength {
		return false
	}
	for _, b := range []byte(name) {
		if (b < '0' || b > '9') && (b < 'a' || b > 'f') {
			return false
		}
	}
	return true
}

func validBoxes(boxes []string) bool {
	return len(boxes) <= maxBoxes && !slices.ContainsFunc(boxes, func(box string) bool {
		return !validBox(box)
	})
}

// RoomOptions configures resource limits. Zero values select the defaults.
type RoomOptions struct {
	// MaxRooms limits codes, and separately the paired devices that wait for
	// calls. Neither can use up the places of the other.
	MaxRooms   int
	TrustProxy bool
}

type Rooms struct {
	mu             sync.Mutex
	rooms          map[string]*room // By slot or box
	maxRooms       int
	codes          int
	listeners      int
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
	waiting     []*roomPeer
	guestNumber uint64
	forwarded   int
	names       []string
}

type roomPeer struct {
	conn      *websocket.Conn
	send      chan []byte
	done      chan struct{}
	closeOnce sync.Once
	expiry    *time.Timer // Only for guests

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
		maxConnections: maxRooms * 4,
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
	case "listen":
		s.serveListener(peer, hello.Boxes)
	case "join":
		s.serveGuest(peer, hello.Slot)
	default:
		peer.fail(reasonBadRequest)
	}
}

func (s *Rooms) serveHost(peer *roomPeer) {
	current, err := s.openRoom(peer)
	if err != nil {
		peer.fail(reasonFull)
		return
	}
	defer func() {
		s.mu.Lock()
		defer s.mu.Unlock()
		s.codes--
		s.closeRoom(current)
	}()
	s.host(peer, current, func(roomMessage) bool { return false })
}

// serveListener lets a paired device be called by any of its names.
func (s *Rooms) serveListener(peer *roomPeer, boxes []string) {
	if !validBoxes(boxes) {
		peer.fail(reasonBadRequest)
		return
	}
	current := &room{host: peer}
	if !s.addListener() {
		peer.fail(reasonFull)
		return
	}
	defer func() {
		s.mu.Lock()
		defer s.mu.Unlock()
		s.listeners--
		s.closeRoom(current)
	}()
	s.listen(current, boxes)
	s.host(peer, current, func(msg roomMessage) bool {
		if !validBoxes(msg.Boxes) {
			return false
		}
		switch msg.Type {
		case "listen":
			s.listen(current, msg.Boxes)
		case "check":
			peer.write(roomMessage{Type: "present", Boxes: s.present(msg.Boxes)})
		default:
			return false
		}
		return true
	})
}

// host serves a room until its host leaves. other handles messages that only
// some hosts may send, and reports whether it did.
func (s *Rooms) host(peer *roomPeer, current *room, other func(roomMessage) bool) {
	expiry := time.AfterFunc(s.hostLifetime, func() { peer.fail(reasonHostExpiry) })
	defer expiry.Stop()

	for {
		var msg roomMessage
		if peer.conn.ReadJSON(&msg) != nil {
			return
		}
		switch msg.Type {
		case "data":
			s.forward(current, peer, msg)
		case "next":
			// The host is finished with this guest and will take another.
			s.dismissGuest(current, msg.Guest)
		default:
			if !other(msg) {
				peer.fail(reasonBadRequest)
				return
			}
		}
	}
}

func (s *Rooms) serveGuest(peer *roomPeer, slot string) {
	if !validCode(slot) && !validBox(slot) {
		peer.fail(reasonBadRequest)
		return
	}
	peer.expiry = time.AfterFunc(s.guestLifetime, func() { peer.fail(reasonGuestExpiry) })
	defer peer.expiry.Stop()
	current, reason := s.joinRoom(slot, peer)
	if reason != "" {
		peer.fail(reason)
		return
	}
	defer s.leaveRoom(current, peer)

	for {
		var msg roomMessage
		if peer.conn.ReadJSON(&msg) != nil {
			return
		}
		if msg.Type != "data" {
			peer.fail(reasonBadRequest)
			return
		}
		s.forward(current, peer, msg)
	}
}

// openRoom allocates an unused slot at random.
func (s *Rooms) openRoom(host *roomPeer) (*room, error) {
	start, err := rand.Int(rand.Reader, big.NewInt(slotCount))
	if err != nil {
		return nil, err
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.codes >= s.maxRooms {
		return nil, errors.New("server full")
	}
	for offset := 0; offset < slotCount; offset++ {
		slot := fmt.Sprintf("%04d", firstSlot+(int(start.Int64())+offset)%slotCount)
		if _, taken := s.rooms[slot]; !taken {
			current := &room{host: host, names: []string{slot}}
			s.rooms[slot] = current
			s.codes++
			host.write(roomMessage{Type: "hosting", Slot: slot})
			return current, nil
		}
	}
	return nil, errors.New("server full")
}

func (s *Rooms) addListener() bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.listeners >= s.maxRooms {
		return false
	}
	s.listeners++
	return true
}

// listen replaces the names of a room. A name that another connection holds is
// taken over: only the device itself and the one it is paired with know it, and
// after a lost connection the old one can linger for a minute.
func (s *Rooms) listen(current *room, boxes []string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.dropNames(current)
	for _, box := range boxes {
		s.rooms[box] = current
	}
	current.names = boxes
	current.host.write(roomMessage{Type: "listening"})
}

// present reports which of the boxes can be called now.
func (s *Rooms) present(boxes []string) []string {
	s.mu.Lock()
	defer s.mu.Unlock()
	var found []string
	for _, box := range boxes {
		if s.rooms[box] != nil {
			found = append(found, box)
		}
	}
	return found
}

// dropNames and closeRoom need the lock.
func (s *Rooms) dropNames(current *room) {
	for _, name := range current.names {
		if s.rooms[name] == current {
			delete(s.rooms, name)
		}
	}
}

func (s *Rooms) closeRoom(current *room) {
	if current.guest != nil {
		current.guest.write(roomMessage{Type: "peer_left"})
		current.guest.finish()
		current.guest = nil
	}
	for _, guest := range current.waiting {
		guest.fail(reasonNoHost)
	}
	current.waiting = nil
	current.host = nil
	s.dropNames(current)
}

func (s *Rooms) joinRoom(name string, guest *roomPeer) (*room, string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	current := s.rooms[name]
	if current == nil {
		return nil, reasonNoHost
	}
	if current.guest != nil {
		// A paired device that is called says itself when it is busy.
		if validBox(name) || len(current.waiting) >= maxWaitingGuests {
			return nil, reasonBusy
		}
		current.waiting = append(current.waiting, guest)
		return current, ""
	}
	current.seat(guest, name)
	return current, ""
}

// seat introduces a guest to the host. It needs the lock.
func (current *room) seat(guest *roomPeer, name string) {
	current.guest = guest
	current.guestNumber++
	current.forwarded = 0
	guest.write(roomMessage{Type: "joined"})
	arrival := roomMessage{Type: "guest", Guest: current.guestNumber}
	if validBox(name) {
		arrival.Slot = name // The host has several.
	}
	current.host.write(arrival)
}

// seatNext is for when the last guest has gone.
func (s *Rooms) seatNext(current *room) {
	current.guest = nil
	if len(current.waiting) == 0 {
		return
	}
	next := current.waiting[0]
	current.waiting = current.waiting[1:]
	// One that has just run out of time is about to leave by itself.
	next.expiry.Reset(s.guestLifetime)
	current.seat(next, "")
}

func (s *Rooms) leaveRoom(current *room, guest *roomPeer) {
	s.mu.Lock()
	defer s.mu.Unlock()
	// The host may already have dismissed this guest or left.
	if current.guest == guest {
		current.host.write(roomMessage{Type: "peer_left", Guest: current.guestNumber})
		s.seatNext(current)
		return
	}
	current.waiting = slices.DeleteFunc(current.waiting, func(it *roomPeer) bool { return it == guest })
}

func (s *Rooms) dismissGuest(current *room, number uint64) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if current.guest != nil && current.guestNumber == number {
		current.guest.write(roomMessage{Type: "peer_left"})
		current.guest.finish()
		s.seatNext(current)
	}
}

// forward relays data. Data for a peer that has just left is discarded: the
// sender is told through peer_left.
func (s *Rooms) forward(current *room, sender *roomPeer, msg roomMessage) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if current.guest == nil {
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
	if current.forwarded > maxMessagesPerGuest ||
		(target == current.host && len(target.send) >= maxUnreadFromGuest) {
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
