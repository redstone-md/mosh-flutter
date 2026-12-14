package main

import (
	"crypto/subtle"
	"io"
	"net"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"

	pt "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/goptlib"
	sf "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/snowflake/v2/client/lib"
)

// One WebRTC peer at a time unless the bridge line says otherwise, as in
// Tor's own client.
const defaultPeers = 1

// gateSetting is the bridge setting that carries Tor's word.
const gateSetting = "mosh-gate"

// gate is the word a connection has to carry; empty until Tor gave one.
var gate atomic.Value

// fromTor says whether a connection's settings carry Tor's current word.
func fromTor(args pt.Args) bool {
	word, _ := gate.Load().(string)
	given, _ := args.Get(gateSetting)
	return word != "" && subtle.ConstantTimeCompare([]byte(given), []byte(word)) == 1
}

// client is the open SOCKS port and the connections through it.
type client struct {
	listener *pt.SocksListener
	shutdown chan struct{}
	carrying sync.WaitGroup
}

func start() (*client, error) {
	listener, err := pt.ListenSocks("tcp", "127.0.0.1:0")
	if err != nil {
		return nil, err
	}
	started := &client{listener: listener, shutdown: make(chan struct{})}
	started.carrying.Add(1)
	go started.accept()
	return started, nil
}

func (c *client) port() int {
	return c.listener.Addr().(*net.TCPAddr).Port
}

// stop closes the port and every connection through it, and returns once
// they are closed. The app never stops a client: the port lives as long as
// the process.
func (c *client) stop() {
	close(c.shutdown)
	c.listener.Close()
	c.carrying.Wait()
}

func (c *client) accept() {
	defer c.carrying.Done()
	for {
		conn, err := c.listener.AcceptSocks()
		if err != nil {
			select {
			case <-c.shutdown:
				return
			default:
			}
			if err, ok := err.(net.Error); ok && err.Temporary() {
				continue
			}
			return
		}
		c.carrying.Add(1)
		go func() {
			defer c.carrying.Done()
			defer conn.Close()
			c.carry(conn)
		}()
	}
}

// carry takes one of arti's connections to the bridge its SOCKS arguments
// describe, until either side closes or the client stops.
func (c *client) carry(conn *pt.SocksConn) {
	if !fromTor(conn.Req.Args) {
		conn.Reject()
		return
	}
	config, err := configured(conn.Req.Args)
	if err != nil {
		conn.Reject()
		return
	}
	transport, err := sf.NewSnowflakeClient(config)
	if err != nil {
		conn.Reject()
		return
	}
	if conn.Grant(&net.TCPAddr{IP: net.IPv4zero, Port: 0}) != nil {
		return
	}
	done := make(chan struct{})
	go func() {
		defer close(done)
		bridge, err := transport.Dial()
		if err != nil {
			return
		}
		defer bridge.Close()
		exchange(conn, bridge)
	}()
	select {
	case <-c.shutdown:
	case <-done:
	}
}

// configured reads a bridge line's settings the way Tor's own client reads
// its SOCKS arguments (snowflake/client/snowflake.go).
func configured(args pt.Args) (sf.ClientConfig, error) {
	config := sf.ClientConfig{Max: defaultPeers}
	text := func(name string, into *string) {
		if value, ok := args.Get(name); ok {
			*into = value
		}
	}
	text("url", &config.BrokerURL)
	text("ampcache", &config.AmpCacheURL)
	text("sqsqueue", &config.SQSQueueURL)
	text("sqscreds", &config.SQSCredsStr)
	text("utls-imitate", &config.UTLSClientID)
	text("fingerprint", &config.BridgeFingerprint)
	text("covertdtls-config", &config.CovertDTLSConfig)
	text("covertdtls-fingerprint", &config.CovertDTLSFingerprint)
	if fronts, ok := args.Get("fronts"); ok && fronts != "" {
		config.FrontDomains = list(fronts)
	} else if front, ok := args.Get("front"); ok && !hasArg(args, "fronts") {
		config.FrontDomains = list(front)
	}
	if ice, ok := args.Get("ice"); ok {
		config.ICEAddresses = list(ice)
	}
	if nosni, ok := args.Get("utls-nosni"); ok {
		answer := strings.ToLower(nosni)
		config.UTLSRemoveSNI = answer == "true" || answer == "yes"
	}
	if peers, ok := args.Get("max"); ok {
		count, err := strconv.Atoi(peers)
		if err != nil {
			return config, err
		}
		config.Max = count
	}
	return config, nil
}

func hasArg(args pt.Args, name string) bool {
	_, ok := args.Get(name)
	return ok
}

func list(commas string) []string {
	return strings.Split(strings.TrimSpace(commas), ",")
}

// exchange copies both ways until one way ends.
func exchange(app, bridge io.ReadWriter) {
	done := make(chan struct{}, 2)
	go func() {
		io.Copy(app, bridge)
		done <- struct{}{}
	}()
	go func() {
		io.Copy(bridge, app)
		done <- struct{}{}
	}()
	<-done
}
