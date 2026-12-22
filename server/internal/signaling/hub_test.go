package signaling

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strings"
	"testing"
	"time"

	"github.com/gorilla/websocket"
)

func dialTestPeer(t *testing.T, serverURL string) *websocket.Conn {
	t.Helper()
	url := "ws" + strings.TrimPrefix(serverURL, "http")
	conn, _, err := websocket.DefaultDialer.Dial(url, nil)
	if err != nil {
		t.Fatalf("dial signalling server: %v", err)
	}
	t.Cleanup(func() { _ = conn.Close() })
	return conn
}

func writeTestMessage(t *testing.T, conn *websocket.Conn, msg Message) {
	t.Helper()
	if err := conn.WriteJSON(msg); err != nil {
		t.Fatalf("write message: %v", err)
	}
}

func readTestMessage(t *testing.T, conn *websocket.Conn) Message {
	t.Helper()
	if err := conn.SetReadDeadline(time.Now().Add(2 * time.Second)); err != nil {
		t.Fatalf("set read deadline: %v", err)
	}
	var msg Message
	if err := conn.ReadJSON(&msg); err != nil {
		t.Fatalf("read message: %v", err)
	}
	return msg
}

func payloadField(t *testing.T, payload json.RawMessage, key string) string {
	t.Helper()
	var fields map[string]string
	if err := json.Unmarshal(payload, &fields); err != nil {
		t.Fatalf("decode payload: %v", err)
	}
	return fields[key]
}

func TestWebSocketMatchForwardAndForgetLifecycle(t *testing.T) {
	hub := NewHub()
	server := httptest.NewServer(http.HandlerFunc(hub.HandleWebSocket))
	t.Cleanup(server.Close)

	peerA := dialTestPeer(t, server.URL)
	peerB := dialTestPeer(t, server.URL)

	writeTestMessage(t, peerA, Message{Type: MsgRegister, Code: "4829"})
	waiting := readTestMessage(t, peerA)
	if waiting.Type != MsgWaiting || waiting.Code != "4829" {
		t.Fatalf("first response = %#v, want waiting for 4829", waiting)
	}

	writeTestMessage(t, peerB, Message{Type: MsgRegister, Code: "4829"})
	matchedA := readTestMessage(t, peerA)
	matchedB := readTestMessage(t, peerB)
	if matchedA.Type != MsgMatched || payloadField(t, matchedA.Payload, "role") != "initiator" {
		t.Fatalf("peer A match = %#v, want initiator", matchedA)
	}
	if matchedB.Type != MsgMatched || payloadField(t, matchedB.Payload, "role") != "receiver" {
		t.Fatalf("peer B match = %#v, want receiver", matchedB)
	}

	opaquePayload := json.RawMessage(`{"ciphertext":"server-must-not-interpret"}`)
	writeTestMessage(t, peerA, Message{Type: MsgRelay, Code: "4829", Payload: opaquePayload})
	relayed := readTestMessage(t, peerB)
	if relayed.Type != MsgRelay || relayed.Code != "4829" {
		t.Fatalf("relayed envelope = %#v", relayed)
	}
	var gotPayload, wantPayload any
	if err := json.Unmarshal(relayed.Payload, &gotPayload); err != nil {
		t.Fatalf("decode relayed payload: %v", err)
	}
	if err := json.Unmarshal(opaquePayload, &wantPayload); err != nil {
		t.Fatalf("decode expected payload: %v", err)
	}
	if gotPayload.(map[string]any)["ciphertext"] != wantPayload.(map[string]any)["ciphertext"] {
		t.Fatalf("relay changed payload: got %s, want %s", relayed.Payload, opaquePayload)
	}

	writeTestMessage(t, peerA, Message{Type: MsgHandshake, Code: "4829"})
	deadline := time.Now().Add(2 * time.Second)
	for {
		hub.mu.RLock()
		_, exists := hub.sessions["4829"]
		hub.mu.RUnlock()
		if !exists {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("completed handshake was not forgotten")
		}
		time.Sleep(time.Millisecond)
	}
	writeTestMessage(t, peerB, Message{Type: MsgRegister, Code: "5931"})
	if msg := readTestMessage(t, peerB); msg.Type != MsgWaiting || msg.Code != "5931" {
		t.Fatalf("matched peer could not register again: %#v", msg)
	}

	peerC := dialTestPeer(t, server.URL)
	writeTestMessage(t, peerC, Message{Type: MsgRegister, Code: "4829"})
	if msg := readTestMessage(t, peerC); msg.Type != MsgWaiting {
		t.Fatalf("reused code response = %#v, want waiting", msg)
	}
}

func TestWebSocketRejectsInvalidAndFullSessions(t *testing.T) {
	hub := NewHub()
	server := httptest.NewServer(http.HandlerFunc(hub.HandleWebSocket))
	t.Cleanup(server.Close)

	invalid := dialTestPeer(t, server.URL)
	writeTestMessage(t, invalid, Message{Type: MsgRegister})
	msg := readTestMessage(t, invalid)
	if msg.Type != MsgError || payloadField(t, msg.Payload, "reason") != "code must contain exactly four digits" {
		t.Fatalf("empty-code response = %#v", msg)
	}

	peerA := dialTestPeer(t, server.URL)
	peerB := dialTestPeer(t, server.URL)
	peerC := dialTestPeer(t, server.URL)
	writeTestMessage(t, peerA, Message{Type: MsgRegister, Code: "7731"})
	_ = readTestMessage(t, peerA)
	writeTestMessage(t, peerB, Message{Type: MsgRegister, Code: "7731"})
	_ = readTestMessage(t, peerA)
	_ = readTestMessage(t, peerB)
	writeTestMessage(t, peerC, Message{Type: MsgRegister, Code: "7731"})
	msg = readTestMessage(t, peerC)
	if msg.Type != MsgError || payloadField(t, msg.Payload, "reason") != "session full" {
		t.Fatalf("full-session response = %#v", msg)
	}
}

func TestForwardsOnlyKnownPeerMessageTypes(t *testing.T) {
	forwarded := []MessageType{
		MsgEndpoint, MsgPublicKey, MsgTransfer, MsgForward, MsgShell, MsgPipe, MsgRelay,
	}
	for _, messageType := range forwarded {
		t.Run(string(messageType), func(t *testing.T) {
			hub := NewHubWithOptions(10, true)
			peerA := &Peer{send: make(chan []byte, 1), done: make(chan struct{}), registeredCode: "4829"}
			peerB := &Peer{send: make(chan []byte, 1), done: make(chan struct{}), registeredCode: "4829"}
			hub.sessions["4829"] = &Session{Code: "4829", PeerA: peerA, PeerB: peerB, CreatedAt: time.Now()}

			want := Message{Type: messageType, Code: "4829", Payload: json.RawMessage(`{"opaque":true}`)}
			hub.handleMessage(peerA, want)
			select {
			case raw := <-peerB.send:
				var got Message
				if err := json.Unmarshal(raw, &got); err != nil {
					t.Fatal(err)
				}
				if got.Type != want.Type || got.Code != want.Code || string(got.Payload) != string(want.Payload) {
					t.Fatalf("forwarded %#v, want %#v", got, want)
				}
			default:
				t.Fatal("message was not forwarded")
			}
		})
	}
}

func TestSessionLimitSecondRegistrationAndRelayDisabled(t *testing.T) {
	hub := NewHubWithOptions(1, false)
	peerA := &Peer{send: make(chan []byte, 4), done: make(chan struct{})}
	peerB := &Peer{send: make(chan []byte, 4), done: make(chan struct{})}

	hub.handleRegister(peerA, "1111")
	_ = <-peerA.send
	hub.handleRegister(peerA, "2222")
	assertQueuedError(t, peerA, "peer already registered")
	hub.handleRegister(peerB, "2222")
	assertQueuedError(t, peerB, "server session limit reached")

	hub.handleRegister(peerB, "1111")
	_ = <-peerA.send
	_ = <-peerB.send
	hub.handleMessage(peerA, Message{Type: MsgRelay, Code: "1111", Payload: json.RawMessage(`"secret"`)})
	assertQueuedError(t, peerA, "relay disabled")
	select {
	case raw := <-peerB.send:
		t.Fatalf("disabled relay forwarded %s", raw)
	default:
	}
}

func assertQueuedError(t *testing.T, peer *Peer, reason string) {
	t.Helper()
	select {
	case raw := <-peer.send:
		var msg Message
		if err := json.Unmarshal(raw, &msg); err != nil {
			t.Fatal(err)
		}
		if msg.Type != MsgError || payloadField(t, msg.Payload, "reason") != reason {
			t.Fatalf("error = %#v, want %q", msg, reason)
		}
	default:
		t.Fatalf("missing error %q", reason)
	}
}

func TestMalformedMessageDisconnectCleanupAndOversizedFrame(t *testing.T) {
	hub := NewHub()
	server := httptest.NewServer(http.HandlerFunc(hub.HandleWebSocket))
	t.Cleanup(server.Close)
	peer := dialTestPeer(t, server.URL)

	if err := peer.WriteMessage(websocket.TextMessage, []byte(`{"type":`)); err != nil {
		t.Fatal(err)
	}
	if got := readTestMessage(t, peer); got.Type != MsgError || payloadField(t, got.Payload, "reason") != "invalid message format" {
		t.Fatalf("malformed response = %#v", got)
	}
	writeTestMessage(t, peer, Message{Type: MsgRegister, Code: "3333"})
	_ = readTestMessage(t, peer)
	_ = peer.Close()
	eventually(t, func() bool {
		hub.mu.RLock()
		defer hub.mu.RUnlock()
		_, exists := hub.sessions["3333"]
		return !exists
	})

	large := dialTestPeer(t, server.URL)
	if err := large.WriteMessage(websocket.TextMessage, []byte(strings.Repeat("x", maxMessageBytes+1))); err != nil {
		t.Fatal(err)
	}
	_ = large.SetReadDeadline(time.Now().Add(2 * time.Second))
	if _, _, err := large.ReadMessage(); err == nil {
		t.Fatal("oversized frame did not close the connection")
	}
}

func TestWebSocketOriginPolicy(t *testing.T) {
	hub := NewHub()
	server := httptest.NewServer(http.HandlerFunc(hub.HandleWebSocket))
	t.Cleanup(server.Close)
	wsURL := "ws" + strings.TrimPrefix(server.URL, "http")

	headers := http.Header{"Origin": []string{"https://evil.example"}}
	if conn, response, err := websocket.DefaultDialer.Dial(wsURL, headers); err == nil {
		_ = conn.Close()
		t.Fatal("cross-origin WebSocket was accepted")
	} else if response == nil || response.StatusCode != http.StatusForbidden {
		t.Fatalf("cross-origin response = %#v, err = %v", response, err)
	}

	origin, _ := url.Parse(server.URL)
	headers.Set("Origin", "http://"+origin.Host)
	conn, _, err := websocket.DefaultDialer.Dial(wsURL, headers)
	if err != nil {
		t.Fatalf("same-origin WebSocket rejected: %v", err)
	}
	_ = conn.Close()
}

func TestConnectionLimitIsBoundedAndReleased(t *testing.T) {
	hub := NewHubWithOptions(1, true)
	server := httptest.NewServer(http.HandlerFunc(hub.HandleWebSocket))
	t.Cleanup(server.Close)
	first := dialTestPeer(t, server.URL)
	second := dialTestPeer(t, server.URL)
	wsURL := "ws" + strings.TrimPrefix(server.URL, "http")

	if conn, response, err := websocket.DefaultDialer.Dial(wsURL, nil); err == nil {
		_ = conn.Close()
		t.Fatal("connection above the configured bound was accepted")
	} else if response == nil || response.StatusCode != http.StatusServiceUnavailable {
		t.Fatalf("limit response = %#v, err = %v", response, err)
	}

	_ = first.Close()
	eventually(t, func() bool {
		hub.mu.RLock()
		defer hub.mu.RUnlock()
		return hub.connections == 1
	})
	replacement := dialTestPeer(t, server.URL)
	_ = replacement.Close()
	_ = second.Close()
}

func eventually(t *testing.T, condition func() bool) {
	t.Helper()
	deadline := time.Now().Add(2 * time.Second)
	for !condition() {
		if time.Now().After(deadline) {
			t.Fatal("condition was not reached")
		}
		time.Sleep(time.Millisecond)
	}
}

func TestCleanupExpiredSessionsNotifiesPeers(t *testing.T) {
	hub := NewHub()
	peerA := &Peer{send: make(chan []byte, 1)}
	peerB := &Peer{send: make(chan []byte, 1)}
	hub.sessions["expired"] = &Session{
		Code:      "expired",
		PeerA:     peerA,
		PeerB:     peerB,
		CreatedAt: time.Now().Add(-handshakeTimeout - time.Second),
	}

	hub.cleanupExpiredSessions()
	if _, exists := hub.sessions["expired"]; exists {
		t.Fatal("expired session was not removed")
	}
	for name, peer := range map[string]*Peer{"peer A": peerA, "peer B": peerB} {
		select {
		case raw := <-peer.send:
			var msg Message
			if err := json.Unmarshal(raw, &msg); err != nil {
				t.Fatalf("decode %s notification: %v", name, err)
			}
			if msg.Type != MsgError || payloadField(t, msg.Payload, "reason") != "session timeout" {
				t.Fatalf("%s notification = %#v", name, msg)
			}
		default:
			t.Fatalf("%s received no timeout notification", name)
		}
	}
}

func TestRejectsPeerSpoofedServerAndUnknownMessages(t *testing.T) {
	for _, messageType := range []MessageType{MsgMatched, MsgWaiting, MsgError, MessageType("future-v2")} {
		hub := NewHub()
		a := &Peer{send: make(chan []byte, 2), done: make(chan struct{})}
		b := &Peer{send: make(chan []byte, 2), done: make(chan struct{})}
		hub.handleRegister(a, "4829")
		<-a.send
		hub.handleRegister(b, "4829")
		<-a.send
		<-b.send
		hub.handleMessage(a, Message{Type: messageType, Code: "4829"})
		assertQueuedError(t, a, "unsupported message type")
		select {
		case raw := <-b.send:
			t.Fatalf("spoofed %s forwarded: %s", messageType, raw)
		default:
		}
	}
}
