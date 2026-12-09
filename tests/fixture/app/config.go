package app

import (
	"os"
)

// LoadEnv loads a value from the environment, returning defaultVal if not set.
func LoadEnv(key, defaultVal string) string {
	if val, ok := os.LookupEnv(key); ok {
		return val
	}
	return defaultVal
}
