package signaling

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/gorilla/websocket"
)

func roomServer(t *testing.T, configure func(*Rooms)) string {
	t.Helper()
	rooms := NewRooms(RoomOptions{})
	rooms.limiter = newClientLimiter(10000, 10000, 10000)
	if configure != nil {
		configure(rooms)
	}
	server := httptest.NewServer(http.HandlerFunc(rooms.HandleWebSocket))
	t.Cleanup(server.Close)
	return "ws" + strings.TrimPrefix(server.URL, "http")
}

func dialRoom(t *testing.T, url string, hello roomMessage) *websocket.Conn {
	t.Helper()
	conn, _, err := websocket.DefaultDialer.Dial(url, nil)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { conn.Close() })
	sendRoom(t, conn, hello)
	return conn
}

func sendRoom(t *testing.T, conn *websocket.Conn, msg roomMessage) {
	t.Helper()
	if err := conn.WriteJSON(msg); err != nil {
		t.Fatal(err)
	}
}

func expectRoom(t *testing.T, conn *websocket.Conn, kind string) roomMessage {
	t.Helper()
	_ = conn.SetReadDeadline(time.Now().Add(5 * time.Second))
	var msg roomMessage
	if err := conn.ReadJSON(&msg); err != nil {
		t.Fatalf("waiting for %q: %v", kind, err)
	}
	if msg.Type != kind {
		t.Fatalf("got %+v, want %q", msg, kind)
	}
	return msg
}

func expectClosed(t *testing.T, conn *websocket.Conn) {
	t.Helper()
	_ = conn.SetReadDeadline(time.Now().Add(5 * time.Second))
	_, data, err := conn.ReadMessage()
	if err == nil {
		t.Fatalf("connection still open, got %s", data)
	}
	if strings.Contains(err.Error(), "timeout") {
		t.Fatal("connection was not closed")
	}
}

func openHost(t *testing.T, url string) (*websocket.Conn, string) {
	t.Helper()
	host := dialRoom(t, url, roomMessage{Type: "host"})
	slot := expectRoom(t, host, "hosting").Slot
	if !validCode(slot) {
		t.Fatalf("bad slot %q", slot)
	}
	return host, slot
}

func expectRefused(t *testing.T, url, slot, reason string) {
	t.Helper()
	guest := dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
	if got := expectRoom(t, guest, "error").Reason; got != reason {
		t.Fatalf("got reason %q, want %q", got, reason)
	}
	expectClosed(t, guest)
}

func TestRoomRelaysAndHostOutlivesGuests(t *testing.T) {
	url := roomServer(t, nil)
	host, slot := openHost(t, url)

	for want := uint64(1); want <= 3; want++ {
		guest := dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
		expectRoom(t, guest, "joined")
		if got := expectRoom(t, host, "guest").Guest; got != want {
			t.Fatalf("guest number %d, want %d", got, want)
		}

		sendRoom(t, host, roomMessage{Type: "data", Payload: "a", Guest: want})
		if got := expectRoom(t, guest, "data").Payload; got != "a" {
			t.Fatalf("guest got %q", got)
		}
		sendRoom(t, guest, roomMessage{Type: "data", Payload: "b"})
		if got := expectRoom(t, host, "data").Payload; got != "b" {
			t.Fatalf("host got %q", got)
		}
		if want%2 == 1 {
			sendRoom(t, host, roomMessage{Type: "next", Guest: want})
			expectRoom(t, guest, "peer_left")
			expectClosed(t, guest)
		} else {
			guest.Close()
			expectRoom(t, host, "peer_left")
		}
	}
}

func TestGuestsOfOneCodeWaitForTheirTurn(t *testing.T) {
	url := roomServer(t, func(rooms *Rooms) { rooms.guestLifetime = 300 * time.Millisecond })
	host, slot := openHost(t, url)
	join := func() *websocket.Conn {
		return dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
	}
	first := join()
	expectRoom(t, first, "joined")
	expectRoom(t, host, "guest")

	// One waits and gives up, and is never introduced.
	gone := join()
	gone.Close()
	time.Sleep(50 * time.Millisecond)
	second := join()
	time.Sleep(50 * time.Millisecond)
	third := join()
	time.Sleep(50 * time.Millisecond)

	// It makes no difference who ends it. Waiting does not count as a visit.
	sendRoom(t, host, roomMessage{Type: "next", Guest: 1})
	expectRoom(t, second, "joined")
	if got := expectRoom(t, host, "guest").Guest; got != 2 {
		t.Fatalf("guest number %d", got)
	}
	time.Sleep(50 * time.Millisecond)
	second.Close()
	expectRoom(t, host, "peer_left")
	expectRoom(t, third, "joined")
	if got := expectRoom(t, host, "guest").Guest; got != 3 {
		t.Fatalf("guest number %d", got)
	}
	sendRoom(t, third, roomMessage{Type: "data", Payload: "hello"})
	if got := expectRoom(t, host, "data"); got.Payload != "hello" || got.Guest != 3 {
		t.Fatalf("host got %+v", got)
	}

	// There is an end to it, and nobody waits for a host that left.
	var waiting []*websocket.Conn
	for range maxWaitingGuests {
		waiting = append(waiting, join())
		time.Sleep(2 * time.Millisecond)
	}
	expectRefused(t, url, slot, reasonBusy)
	host.Close()
	for _, guest := range waiting {
		if got := expectRoom(t, guest, "error").Reason; got != reasonNoHost {
			t.Fatalf("got reason %q", got)
		}
	}
}

func TestJoinWithoutHostFailsImmediately(t *testing.T) {
	url := roomServer(t, nil)
	expectRefused(t, url, "7421", reasonNoHost)
	for _, slot := range []string{"", "123", "12345", "12a4", "7421-K7M-Q2X"} {
		expectRefused(t, url, slot, reasonBadRequest)
	}
}

func TestHostMessagesNeverReachTheWrongGuest(t *testing.T) {
	url := roomServer(t, nil)
	host, slot := openHost(t, url)
	first := dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
	expectRoom(t, host, "guest")
	first.Close()
	expectRoom(t, host, "peer_left")

	second := dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
	expectRoom(t, second, "joined")
	expectRoom(t, host, "guest")
	sendRoom(t, host, roomMessage{Type: "data", Payload: "stale", Guest: 1})
	sendRoom(t, host, roomMessage{Type: "next", Guest: 1})
	sendRoom(t, host, roomMessage{Type: "data", Payload: "current", Guest: 2})
	if got := expectRoom(t, second, "data").Payload; got != "current" {
		t.Fatalf("got %q", got)
	}
}

func TestHostLeavingClosesTheRoom(t *testing.T) {
	url := roomServer(t, nil)
	host, slot := openHost(t, url)
	guest := dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
	expectRoom(t, guest, "joined")
	host.Close()
	expectRoom(t, guest, "peer_left")
	expectClosed(t, guest)
	expectRefused(t, url, slot, reasonNoHost)
}

func TestIdleHostStaysWhileGuestsExpire(t *testing.T) {
	const pongTimeout = time.Second
	url := roomServer(t, func(s *Rooms) {
		s.guestLifetime = pongTimeout * 3 / 2
		s.pingInterval = pongTimeout / 10
		s.pongTimeout = pongTimeout
	})
	host, slot := openHost(t, url)
	// Like a real client, the host reads all the time, which answers pings.
	events := make(chan string, 10)
	_ = host.SetReadDeadline(time.Now().Add(10 * time.Second))
	go func() {
		defer close(events)
		for {
			var msg roomMessage
			if host.ReadJSON(&msg) != nil {
				return
			}
			events <- msg.Type
		}
	}()

	for range 2 {
		guest := dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
		expectRoom(t, guest, "joined")
		if got := expectRoom(t, guest, "error").Reason; got != reasonGuestExpiry {
			t.Fatalf("got %q", got)
		}
		for _, want := range []string{"guest", "peer_left"} {
			if got := <-events; got != want {
				t.Fatalf("host saw %q, want %q", got, want)
			}
		}
		time.Sleep(pongTimeout * 3 / 2)
	}
}

func TestUnresponsivePeersAreDropped(t *testing.T) {
	url := roomServer(t, func(s *Rooms) {
		s.pingInterval = 50 * time.Millisecond
		s.pongTimeout = 200 * time.Millisecond
		s.helloTimeout = 200 * time.Millisecond
	})
	host, slot := openHost(t, url)
	host.SetPingHandler(func(string) error { return nil }) // never answers
	time.Sleep(500 * time.Millisecond)
	expectRefused(t, url, slot, reasonNoHost)

	silent, _, err := websocket.DefaultDialer.Dial(url, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer silent.Close()
	expectClosed(t, silent)
}

func TestRoomLimits(t *testing.T) {
	url := roomServer(t, func(s *Rooms) { s.maxRooms = 1 })
	host, slot := openHost(t, url)
	extra := dialRoom(t, url, roomMessage{Type: "host"})
	if got := expectRoom(t, extra, "error").Reason; got != reasonFull {
		t.Fatalf("got %q", got)
	}

	guest := dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
	expectRoom(t, guest, "joined")
	expectRoom(t, host, "guest")
	for i := 0; i <= maxMessagesPerGuest; i++ {
		sendRoom(t, guest, roomMessage{Type: "data", Payload: "x"})
		if i < maxMessagesPerGuest {
			expectRoom(t, host, "data")
		}
	}
	if got := expectRoom(t, guest, "error").Reason; got != reasonMessageCap {
		t.Fatalf("got %q", got)
	}
	expectRoom(t, host, "peer_left")

	oversized := dialRoom(t, url, roomMessage{Type: "join", Slot: slot})
	expectRoom(t, oversized, "joined")
	_ = oversized.WriteJSON(roomMessage{Type: "data", Payload: strings.Repeat("x", maxRoomMessageBytes)})
	expectClosed(t, oversized)
}

func TestGuessingIsRateLimited(t *testing.T) {
	url := roomServer(t, func(s *Rooms) {
		s.limiter = newClientLimiter(clientBurst, clientPerMinute, clientMaxConcurrent)
	})
	accepted := 0
	for i := 0; i < clientBurst*3; i++ {
		conn, response, err := websocket.DefaultDialer.Dial(url, nil)
		if err == nil {
			accepted++
			conn.Close()
		} else if response == nil || response.StatusCode != http.StatusTooManyRequests {
			t.Fatalf("unexpected failure: %v", err)
		}
	}
	if accepted < clientBurst || accepted > clientBurst+5 {
		t.Fatalf("%d connections accepted, want about %d", accepted, clientBurst)
	}
}

func TestClientLimiterRefillsAndPrunes(t *testing.T) {
	now := time.Unix(0, 0)
	limiter := newClientLimiter(2, 60, 2)
	limiter.now = func() time.Time { return now }
	if !limiter.acquire("a") || !limiter.acquire("a") || limiter.acquire("a") {
		t.Fatal("burst not enforced")
	}
	if !limiter.acquire("b") {
		t.Fatal("clients must not share an allowance")
	}
	now = now.Add(10 * time.Second)
	if limiter.acquire("a") {
		t.Fatal("concurrency limit not enforced")
	}
	limiter.release("a")
	if !limiter.acquire("a") {
		t.Fatal("allowance did not refill")
	}
	limiter.release("a")
	limiter.release("a")
	limiter.release("b")
	now = now.Add(time.Minute)
	limiter.prune()
	if len(limiter.clients) != 0 {
		t.Fatal("idle clients were not forgotten")
	}
}

func TestClientKey(t *testing.T) {
	for _, test := range []struct {
		remote    string
		forwarded []string
		trust     bool
		want      string
	}{
		{"192.0.2.1:99", []string{"203.0.113.9"}, false, "192.0.2.1"},
		{"10.0.0.1:99", []string{"203.0.113.9"}, true, "203.0.113.9"},
		{"10.0.0.1:99", []string{"1.1.1.1, 203.0.113.9"}, true, "203.0.113.9"},
		{"10.0.0.1:99", []string{"1.1.1.1", "203.0.113.9"}, true, "203.0.113.9"},
		{"10.0.0.1:99", []string{"nonsense"}, true, "10.0.0.1"},
		{"10.0.0.1:99", nil, true, "10.0.0.1"},
		{"[2001:db8:1:2:3:4:5:6]:99", nil, false, "2001:db8:1:2::"},
		{"[::ffff:192.0.2.1]:99", nil, false, "192.0.2.1"},
	} {
		request := httptest.NewRequest(http.MethodGet, "/", nil)
		request.RemoteAddr = test.remote
		for _, value := range test.forwarded {
			request.Header.Add("X-Forwarded-For", value)
		}
		if got := clientKey(request, test.trust); got != test.want {
			t.Errorf("%+v: got %q", test, got)
		}
	}
}

func TestOtherWebsitesCannotConnect(t *testing.T) {
	url := roomServer(t, nil)
	host := strings.TrimPrefix(url, "ws://")
	host, _, _ = strings.Cut(host, "/")
	for origin, allowed := range map[string]bool{
		"":                     true,
		"http://" + host:       true,
		"https://evil.example": false,
		"null":                 false,
	} {
		header := http.Header{}
		if origin != "" {
			header.Set("Origin", origin)
		}
		conn, _, err := websocket.DefaultDialer.Dial(url, header)
		if (err == nil) != allowed {
			t.Errorf("origin %q: allowed = %v, want %v", origin, err == nil, allowed)
		}
		if conn != nil {
			conn.Close()
		}
	}
}

func box(digit string) string { return strings.Repeat(digit, boxLength) }

func TestPairedDeviceIsCalledByItsNames(t *testing.T) {
	url := roomServer(t, nil)
	host := dialRoom(t, url, roomMessage{Type: "listen", Boxes: []string{box("a"), box("b")}})
	expectRoom(t, host, "listening")

	for number, name := range []string{box("b"), box("a")} {
		guest := dialRoom(t, url, roomMessage{Type: "join", Slot: name})
		expectRoom(t, guest, "joined")
		arrival := expectRoom(t, host, "guest")
		if arrival.Slot != name || arrival.Guest != uint64(number+1) {
			t.Fatalf("got %+v", arrival)
		}
		expectRefused(t, url, name, reasonBusy)
		sendRoom(t, guest, roomMessage{Type: "data", Payload: "hello"})
		if got := expectRoom(t, host, "data").Payload; got != "hello" {
			t.Fatalf("host got %q", got)
		}
		sendRoom(t, host, roomMessage{Type: "next", Guest: arrival.Guest})
		expectRoom(t, guest, "peer_left")
	}

	// Removing a paired device takes its name away at once.
	sendRoom(t, host, roomMessage{Type: "listen", Boxes: []string{box("a")}})
	expectRoom(t, host, "listening")
	expectRefused(t, url, box("b"), reasonNoHost)

	sendRoom(t, host, roomMessage{Type: "check", Boxes: []string{box("a"), box("b")}})
	if got := expectRoom(t, host, "present").Boxes; len(got) != 1 || got[0] != box("a") {
		t.Fatalf("present: %v", got)
	}
}

func TestNewestConnectionKeepsTheName(t *testing.T) {
	url := roomServer(t, nil)
	listen := roomMessage{Type: "listen", Boxes: []string{box("a")}}
	old := dialRoom(t, url, listen)
	expectRoom(t, old, "listening")
	current := dialRoom(t, url, listen)
	expectRoom(t, current, "listening")
	old.Close()
	time.Sleep(50 * time.Millisecond)
	guest := dialRoom(t, url, roomMessage{Type: "join", Slot: box("a")})
	expectRoom(t, guest, "joined")
	expectRoom(t, current, "guest")

	current.Close()
	expectRoom(t, guest, "peer_left")
	expectRefused(t, url, box("a"), reasonNoHost)
}

func TestListenersAndCodesHaveSeparateLimits(t *testing.T) {
	url := roomServer(t, func(rooms *Rooms) { rooms.maxRooms = 1 })
	listener := dialRoom(t, url, roomMessage{Type: "listen", Boxes: []string{box("a")}})
	expectRoom(t, listener, "listening")
	second := dialRoom(t, url, roomMessage{Type: "listen", Boxes: []string{box("b")}})
	if got := expectRoom(t, second, "error").Reason; got != reasonFull {
		t.Fatalf("reason %q", got)
	}
	openHost(t, url)
	third := dialRoom(t, url, roomMessage{Type: "host"})
	if got := expectRoom(t, third, "error").Reason; got != reasonFull {
		t.Fatalf("reason %q", got)
	}
}

func TestOnlyWellFormedNamesAreAccepted(t *testing.T) {
	url := roomServer(t, nil)
	many := make([]string, maxBoxes+1)
	for i := range many {
		many[i] = box("a")
	}
	for _, boxes := range [][]string{{"7421"}, {""}, {box("A")}, {box("a") + "a"}, many} {
		peer := dialRoom(t, url, roomMessage{Type: "listen", Boxes: boxes})
		if got := expectRoom(t, peer, "error").Reason; got != reasonBadRequest {
			t.Fatalf("reason %q", got)
		}
	}
	// Someone with a code is not a listener and cannot become one.
	host, _ := openHost(t, url)
	sendRoom(t, host, roomMessage{Type: "listen", Boxes: []string{box("a")}})
	if got := expectRoom(t, host, "error").Reason; got != reasonBadRequest {
		t.Fatalf("reason %q", got)
	}
}

func TestFloodingGuestLosesItsPlaceAndNotTheHost(t *testing.T) {
	// Without a writer, nothing the host is sent ever leaves its buffer.
	peer := func() *roomPeer {
		return &roomPeer{send: make(chan []byte, roomPeerBuffer), done: make(chan struct{})}
	}
	rooms := NewRooms(RoomOptions{})
	host, guest := peer(), peer()
	current := &room{host: host}
	rooms.listen(current, []string{box("a")})
	if _, reason := rooms.joinRoom(box("a"), guest); reason != "" {
		t.Fatal(reason)
	}
	for range maxMessagesPerGuest {
		rooms.forward(current, guest, roomMessage{Type: "data", Payload: "x"})
	}
	select {
	case <-host.done:
		t.Fatal("the host was cut off")
	default:
	}
	if len(host.send) > maxUnreadFromGuest {
		t.Fatalf("%d messages are waiting for the host", len(host.send))
	}
}
