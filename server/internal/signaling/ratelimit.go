package signaling

import (
	"net"
	"net/http"
	"strings"
	"sync"
	"time"
)

const maxTrackedClients = 50000

// clientLimiter bounds, per client address, how many connections may be open
// at once and how quickly new ones may be made. Every attempt to guess a code
// needs its own connection, so this also bounds the guessing rate.
type clientLimiter struct {
	mu            sync.Mutex
	clients       map[string]*clientUsage
	burst         float64
	perSecond     float64
	maxConcurrent int
	now           func() time.Time
}

type clientUsage struct {
	tokens float64
	last   time.Time
	open   int
}

func newClientLimiter(burst int, perMinute float64, maxConcurrent int) *clientLimiter {
	return &clientLimiter{
		clients:       make(map[string]*clientUsage),
		burst:         float64(burst),
		perSecond:     perMinute / 60,
		maxConcurrent: maxConcurrent,
		now:           time.Now,
	}
}

// acquire reserves a connection for key. The caller must release it.
func (l *clientLimiter) acquire(key string) bool {
	l.mu.Lock()
	defer l.mu.Unlock()

	now := l.now()
	usage, known := l.clients[key]
	if !known {
		if len(l.clients) >= maxTrackedClients {
			return false
		}
		usage = &clientUsage{tokens: l.burst, last: now}
		l.clients[key] = usage
	}
	usage.tokens = min(l.burst, usage.tokens+now.Sub(usage.last).Seconds()*l.perSecond)
	usage.last = now
	if usage.tokens < 1 || usage.open >= l.maxConcurrent {
		return false
	}
	usage.tokens--
	usage.open++
	return true
}

func (l *clientLimiter) release(key string) {
	l.mu.Lock()
	defer l.mu.Unlock()
	if usage := l.clients[key]; usage != nil && usage.open > 0 {
		usage.open--
	}
}

// prune forgets clients that are idle and have regained their full allowance.
func (l *clientLimiter) prune() {
	l.mu.Lock()
	defer l.mu.Unlock()
	now := l.now()
	for key, usage := range l.clients {
		if usage.open == 0 && usage.tokens+now.Sub(usage.last).Seconds()*l.perSecond >= l.burst {
			delete(l.clients, key)
		}
	}
}

// clientKey identifies the client for rate limiting. IPv6 clients are grouped
// by /64, because one subscriber normally controls that whole range.
//
// X-Forwarded-For is only used when the operator says a proxy sits in front,
// and then only its last entry: earlier entries are supplied by the client.
func clientKey(r *http.Request, trustProxy bool) string {
	host, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil {
		host = r.RemoteAddr
	}
	if trustProxy {
		if values := r.Header.Values("X-Forwarded-For"); len(values) > 0 {
			parts := strings.Split(values[len(values)-1], ",")
			if last := strings.TrimSpace(parts[len(parts)-1]); net.ParseIP(last) != nil {
				host = last
			}
		}
	}
	ip := net.ParseIP(host)
	if ip == nil {
		return host
	}
	if v4 := ip.To4(); v4 != nil {
		return v4.String()
	}
	return ip.Mask(net.CIDRMask(64, 128)).String()
}
