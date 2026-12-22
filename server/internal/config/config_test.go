package config

import "testing"

func TestLoadDefaults(t *testing.T) {
	t.Setenv("PUNCH_PORT", "")
	t.Setenv("PUNCH_RELAY_ENABLED", "")
	t.Setenv("PUNCH_MAX_SESSIONS", "")
	t.Setenv("PUNCH_TRUST_PROXY", "")

	cfg := Load()
	if cfg.Port != "8080" {
		t.Fatalf("Port = %q, want 8080", cfg.Port)
	}
	if cfg.TrustProxy {
		t.Fatal("TrustProxy must be opt-in")
	}
	if !cfg.RelayEnabled {
		t.Fatal("RelayEnabled = false, want true")
	}
	if cfg.MaxSessions != 1000 {
		t.Fatalf("MaxSessions = %d, want 1000", cfg.MaxSessions)
	}
}

func TestLoadOverrides(t *testing.T) {
	t.Setenv("PUNCH_PORT", "9090")
	t.Setenv("PUNCH_RELAY_ENABLED", "false")
	t.Setenv("PUNCH_MAX_SESSIONS", "25")
	t.Setenv("PUNCH_TRUST_PROXY", "true")

	cfg := Load()
	if cfg.Port != "9090" {
		t.Fatalf("Port = %q, want 9090", cfg.Port)
	}
	if !cfg.TrustProxy {
		t.Fatal("TrustProxy = false, want true")
	}
	if cfg.RelayEnabled {
		t.Fatal("RelayEnabled = true, want false")
	}
	if cfg.MaxSessions != 25 {
		t.Fatalf("MaxSessions = %d, want 25", cfg.MaxSessions)
	}
}

func TestLoadFallsBackForInvalidValues(t *testing.T) {
	t.Setenv("PUNCH_RELAY_ENABLED", "sometimes")
	t.Setenv("PUNCH_MAX_SESSIONS", "many")

	cfg := Load()
	if !cfg.RelayEnabled {
		t.Fatal("RelayEnabled = false, want fallback true")
	}
	if cfg.MaxSessions != 1000 {
		t.Fatalf("MaxSessions = %d, want fallback 1000", cfg.MaxSessions)
	}
}

func TestLoadFallsBackForNonPositiveSessionLimit(t *testing.T) {
	for _, value := range []string{"0", "-1", "100001"} {
		t.Run(value, func(t *testing.T) {
			t.Setenv("PUNCH_MAX_SESSIONS", value)
			if got := Load().MaxSessions; got != 1000 {
				t.Fatalf("MaxSessions = %d, want fallback 1000", got)
			}
		})
	}
}
