// The Snowflake pluggable transport as a library Mosh loads: Tor's own
// client behind a loopback SOCKS5 port, for arti to use as a transport it
// did not start (docs/ADR/0061).
//
// Snowflake has no Rust client, and a phone starts no transport program, so
// the Tor Project's Go client library runs here, in a Go runtime of its
// own beside Moss's. The library is opened only when a saved bridge needs
// it.
package main

import "C"

import (
	"io"
	"log"
	"sync"
)

var (
	mu      sync.Mutex
	running *client
)

// MoshSnowflake_Start opens the SOCKS port and gives its number. A port
// that is already open is given again. 0 means it could not be opened.
//
// Any program on the device can connect to the port. From this call on it
// carries only connections whose bridge settings hold word under
// "mosh-gate": Tor is given a new word at each of its starts.
//
//export MoshSnowflake_Start
func MoshSnowflake_Start(word *C.char) C.int {
	mu.Lock()
	defer mu.Unlock()
	gate.Store(C.GoString(word))
	if running == nil {
		// The library's log names brokers, proxies and addresses.
		log.SetOutput(io.Discard)
		started, err := start()
		if err != nil {
			return 0
		}
		running = started
	}
	return C.int(running.port())
}

func main() {}
