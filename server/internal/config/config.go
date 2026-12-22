package config

import (
	"os"
	"strconv"
)

// Config holds all server configuration loaded from environment variables.
type Config struct {
	Port         string
	RelayEnabled bool
	MaxSessions  int
	// TrustProxy makes rate limits use X-Forwarded-For. Enable it only when a
	// reverse proxy that sets the header is the sole way to reach the server.
	TrustProxy bool
}

// Load reads configuration from environment variables with sensible defaults.
func Load() *Config {
	return &Config{
		Port:         getEnv("PUNCH_PORT", "8080"),
		RelayEnabled: getEnvBool("PUNCH_RELAY_ENABLED", true),
		MaxSessions:  getEnvInt("PUNCH_MAX_SESSIONS", 1000),
		TrustProxy:   getEnvBool("PUNCH_TRUST_PROXY", false),
	}
}

func getEnv(key, fallback string) string {
	if val := os.Getenv(key); val != "" {
		return val
	}
	return fallback
}

func getEnvBool(key string, fallback bool) bool {
	val := os.Getenv(key)
	if val == "" {
		return fallback
	}
	b, err := strconv.ParseBool(val)
	if err != nil {
		return fallback
	}
	return b
}

func getEnvInt(key string, fallback int) int {
	val := os.Getenv(key)
	if val == "" {
		return fallback
	}
	i, err := strconv.Atoi(val)
	if err != nil || i < 1 || i > 100000 {
		return fallback
	}
	return i
}
