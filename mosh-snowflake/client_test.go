package main

import (
	"reflect"
	"testing"

	pt "gitlab.torproject.org/tpo/anti-censorship/pluggable-transports/goptlib"
)

func args(pairs ...string) pt.Args {
	args := pt.Args{}
	for i := 0; i < len(pairs); i += 2 {
		args.Add(pairs[i], pairs[i+1])
	}
	return args
}

func TestABridgeLinesSettingsBecomeTheClientsConfig(t *testing.T) {
	config, err := configured(args(
		"url", "https://broker.example/",
		"fronts", "a.example,b.example",
		"front", "ignored.example",
		"ice", "stun:one.example:3478,stun:two.example:3478",
		"utls-imitate", "hellorandomizedalpn",
		"utls-nosni", "Yes",
		"fingerprint", "2B280B23E1107BB62ABFC40DDCC8824814F80A72",
		"max", "3",
	))
	if err != nil {
		t.Fatal(err)
	}
	if config.BrokerURL != "https://broker.example/" || config.Max != 3 || !config.UTLSRemoveSNI {
		t.Fatalf("config: %+v", config)
	}
	if !reflect.DeepEqual(config.FrontDomains, []string{"a.example", "b.example"}) {
		t.Fatalf("fronts: %v", config.FrontDomains)
	}
	if len(config.ICEAddresses) != 2 || config.UTLSClientID != "hellorandomizedalpn" {
		t.Fatalf("config: %+v", config)
	}
}

func TestOneFrontIsReadWhenNoListIsGiven(t *testing.T) {
	config, err := configured(args("front", "only.example"))
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(config.FrontDomains, []string{"only.example"}) || config.Max != defaultPeers {
		t.Fatalf("config: %+v", config)
	}
}

func TestAPeerCountThatIsNoNumberIsRefused(t *testing.T) {
	if _, err := configured(args("max", "many")); err == nil {
		t.Fatal("accepted")
	}
}

func TestStoppingClosesThePort(t *testing.T) {
	started, err := start()
	if err != nil {
		t.Fatal(err)
	}
	if started.port() == 0 {
		t.Fatal("no port")
	}
	started.stop()
	if _, err := started.listener.Accept(); err == nil {
		t.Fatal("still accepting")
	}
}

func TestOnlyAConnectionWithTorsCurrentWordIsCarried(t *testing.T) {
	gate.Store("")
	if fromTor(args()) || fromTor(args(gateSetting, "")) {
		t.Fatal("carried before Tor gave a word")
	}
	gate.Store("first")
	if !fromTor(args("url", "https://broker.example/", gateSetting, "first")) {
		t.Fatal("Tor's connection turned away")
	}
	if fromTor(args("url", "https://broker.example/")) || fromTor(args(gateSetting, "guess")) {
		t.Fatal("carried without the word")
	}
	gate.Store("second")
	if fromTor(args(gateSetting, "first")) {
		t.Fatal("carried with the word of an earlier start")
	}
}
