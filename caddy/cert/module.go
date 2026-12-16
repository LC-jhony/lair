// Package cert registers `tls.get_certificate.lair`: certificates issued on
// demand from Lair's local CA for any name under the local TLD, so every
// subdomain level, alias and unknown name gets HTTPS without a file per name.
//
// It is the piece stock Caddy lacks (Flock has the same module in its own
// binary): Caddy can only load static certificate files without it.
package cert

import (
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/pem"
	"fmt"
	"math/big"
	"net"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"github.com/caddyserver/caddy/v2"
	"github.com/caddyserver/caddy/v2/caddyconfig/caddyfile"

	"lair/caddy/home"
)

func init() {
	caddy.RegisterModule(Module{})
}

// Module is Caddy's `get_certificate lair`.
type Module struct{}

// CaddyModule implements caddy.Module.
func (Module) CaddyModule() caddy.ModuleInfo {
	return caddy.ModuleInfo{
		ID:  "tls.get_certificate.lair",
		New: func() caddy.Module { return new(Module) },
	}
}

// UnmarshalCaddyfile reads `lair`, the module name, and nothing else.
func (m *Module) UnmarshalCaddyfile(d *caddyfile.Dispenser) error {
	d.Next()
	if d.NextArg() {
		return d.ArgErr()
	}
	return nil
}

// GetCertificate implements certmagic.Manager: Caddy calls it for every TLS
// handshake no static certificate answers.
func (m *Module) GetCertificate(_ context.Context, hello *tls.ClientHelloInfo) (*tls.Certificate, error) {
	name := strings.TrimSuffix(strings.ToLower(hello.ServerName), ".")
	if name == "" {
		return nil, fmt.Errorf("no name in the handshake")
	}
	if hello.Conn != nil && !loopback(hello.Conn.RemoteAddr()) {
		return nil, fmt.Errorf("not a local client")
	}
	if tld := os.Getenv("LAIR_TLD"); tld != "" && name != tld && !strings.HasSuffix(name, "."+tld) {
		return nil, fmt.Errorf("no certificate for %q: only *.%s is served", name, tld)
	}

	return authority().certificate(name)
}

// loopback reports whether a connection is from this machine: remote clients
// are refused per request anyway, and certificates aren't issued for them.
func loopback(addr net.Addr) bool {
	tcp, ok := addr.(*net.TCPAddr)
	if !ok {
		return true // e.g. QUIC: Caddy's listener only accepts what it bound
	}
	return tcp.IP.IsLoopback()
}

// authority is the shared CA and the leaves it signed, one process-wide cache.
var shared = &cache{}

func authority() *cache { return shared }

type cache struct {
	mu     sync.Mutex
	dir    string
	ca     *loadedCA
	leaves map[string]*tls.Certificate
}

type loadedCA struct {
	cert    *x509.Certificate
	key     *ecdsa.PrivateKey
	certMod time.Time
	keyMod  time.Time
}

// certificate returns the leaf for name, issuing and caching it the first time.
func (a *cache) certificate(name string) (*tls.Certificate, error) {
	a.mu.Lock()
	defer a.mu.Unlock()

	dir := home.Dir()
	if a.dir != dir {
		// Another data directory (a test, an isolated instance): start over.
		a.dir, a.ca, a.leaves = dir, nil, nil
	}

	ca, err := a.current()
	if err != nil {
		return nil, err
	}
	if leaf, ok := a.leaves[name]; ok {
		return leaf, nil
	}

	leaf, err := issue(ca, name)
	if err != nil {
		return nil, err
	}
	if a.leaves == nil {
		a.leaves = map[string]*tls.Certificate{}
	}
	a.leaves[name] = leaf
	return leaf, nil
}

// current loads the CA, reloading it when its files change (a new CA is
// created after an uninstall, say).
func (a *cache) current() (*loadedCA, error) {
	certPath := filepath.Join(a.dir, "certs", "ca.crt")
	keyPath := filepath.Join(a.dir, "certs", "ca.key")

	certInfo, err := os.Stat(certPath)
	if err != nil {
		return nil, fmt.Errorf("Lair's certificate authority: %w", err)
	}
	keyInfo, err := os.Stat(keyPath)
	if err != nil {
		return nil, fmt.Errorf("Lair's certificate authority: %w", err)
	}

	if a.ca != nil && a.ca.certMod.Equal(certInfo.ModTime()) && a.ca.keyMod.Equal(keyInfo.ModTime()) {
		return a.ca, nil
	}

	ca, err := loadCA(certPath, keyPath)
	if err != nil {
		return nil, err
	}
	ca.certMod, ca.keyMod = certInfo.ModTime(), keyInfo.ModTime()
	a.ca, a.leaves = ca, nil
	return ca, nil
}

func loadCA(certPath, keyPath string) (*loadedCA, error) {
	certPEM, err := os.ReadFile(certPath)
	if err != nil {
		return nil, err
	}
	keyPEM, err := os.ReadFile(keyPath)
	if err != nil {
		return nil, err
	}

	certBlock, _ := pem.Decode(certPEM)
	if certBlock == nil {
		return nil, fmt.Errorf("%s: no certificate", certPath)
	}
	cert, err := x509.ParseCertificate(certBlock.Bytes)
	if err != nil {
		return nil, err
	}

	keyBlock, _ := pem.Decode(keyPEM)
	if keyBlock == nil {
		return nil, fmt.Errorf("%s: no key", keyPath)
	}
	parsed, err := x509.ParsePKCS8PrivateKey(keyBlock.Bytes)
	if err != nil {
		return nil, err
	}
	key, ok := parsed.(*ecdsa.PrivateKey)
	if !ok {
		return nil, fmt.Errorf("%s: not an ECDSA key", keyPath)
	}

	return &loadedCA{cert: cert, key: key}, nil
}

// issue signs a leaf for name with the CA, valid for a year or the CA's term.
func issue(ca *loadedCA, name string) (*tls.Certificate, error) {
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		return nil, err
	}

	serial, err := rand.Int(rand.Reader, new(big.Int).Lsh(big.NewInt(1), 128))
	if err != nil {
		return nil, err
	}

	now := time.Now()
	notAfter := now.Add(365 * 24 * time.Hour)
	if notAfter.After(ca.cert.NotAfter) {
		notAfter = ca.cert.NotAfter
	}

	template := &x509.Certificate{
		SerialNumber:          serial,
		Subject:               pkix.Name{CommonName: name},
		NotBefore:             now.Add(-time.Hour),
		NotAfter:              notAfter,
		KeyUsage:              x509.KeyUsageDigitalSignature | x509.KeyUsageKeyEncipherment,
		ExtKeyUsage:           []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
		DNSNames:              []string{name},
		BasicConstraintsValid: true,
	}

	der, err := x509.CreateCertificate(rand.Reader, template, ca.cert, &key.PublicKey, ca.key)
	if err != nil {
		return nil, err
	}
	leaf, err := x509.ParseCertificate(der)
	if err != nil {
		return nil, err
	}

	return &tls.Certificate{
		Certificate: [][]byte{der, ca.cert.Raw},
		PrivateKey:  key,
		Leaf:        leaf,
	}, nil
}
