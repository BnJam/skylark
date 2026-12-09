package app

import (
	"fmt"
	"strings"
)

// Run is the main entry point for the application.
func Run(args []string) error {
	if len(args) == 0 {
		return fmt.Errorf("no arguments provided")
	}
	name := strings.Join(args, " ")
	msg := Greet(name)
	fmt.Println(msg)
	return nil
}

// Greet returns a greeting string for the given name.
func Greet(name string) string {
	name = strings.TrimSpace(name)
	if name == "" {
		name = "World"
	}
	return fmt.Sprintf("Hello, %s!", name)
}
