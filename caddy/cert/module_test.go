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
	"math/big"
	"net"
	"os"
	"path/filepath"
	"testing"
	"time"
)

// writeCA puts a Lair-like CA (ECDSA, name-constrained to .test) in dir and
// returns its certificate.
func writeCA(t *testing.T, dir string) *x509.Certificate {
	t.Helper()

	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}

	template := &x509.Certificate{
		SerialNumber:                big.NewInt(1),
		Subject:                     pkix.Name{CommonName: "Lair Local CA (test)"},
		NotBefore:                   time.Now().Add(-time.Hour),
		NotAfter:                    time.Now().Add(24 * time.Hour),
		KeyUsage:                    x509.KeyUsageCertSign,
		BasicConstraintsValid:       true,
		IsCA:                        true,
		PermittedDNSDomainsCritical: true,
		PermittedDNSDomains:         []string{".test", "test", "localhost"},
	}

	der, err := x509.CreateCertificate(rand.Reader, template, template, &key.PublicKey, key)
	if err != nil {
		t.Fatal(err)
	}
	certificate, err := x509.ParseCertificate(der)
	if err != nil {
		t.Fatal(err)
	}

	certs := filepath.Join(dir, "certs")
	if err := os.MkdirAll(certs, 0o755); err != nil {
		t.Fatal(err)
	}

	certPEM := pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: der})
	keyDER, err := x509.MarshalPKCS8PrivateKey(key)
	if err != nil {
		t.Fatal(err)
	}
	keyPEM := pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: keyDER})

	if err := os.WriteFile(filepath.Join(certs, "ca.crt"), certPEM, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(certs, "ca.key"), keyPEM, 0o600); err != nil {
		t.Fatal(err)
	}

	return certificate
}

func TestIssuesForAnyDepthUnderTheTld(t *testing.T) {
	dir := t.TempDir()
	ca := writeCA(t, dir)
	t.Setenv("LAIR_HOME", dir)
	t.Setenv("LAIR_TLD", "test")

	module := &Module{}
	leaf, err := module.GetCertificate(context.Background(), &tls.ClientHelloInfo{ServerName: "a.b.app.test"})
	if err != nil {
		t.Fatal(err)
	}

	parsed, err := x509.ParseCertificate(leaf.Certificate[0])
	if err != nil {
		t.Fatal(err)
	}

	roots := x509.NewCertPool()
	roots.AddCert(ca)
	if _, err := parsed.Verify(x509.VerifyOptions{Roots: roots, DNSName: "a.b.app.test"}); err != nil {
		t.Fatalf("the leaf doesn't verify: %v", err)
	}

	again, err := module.GetCertificate(context.Background(), &tls.ClientHelloInfo{ServerName: "a.b.app.test"})
	if err != nil {
		t.Fatal(err)
	}
	if again != leaf {
		t.Fatal("the same name should be cached")
	}
}

func TestRefusesNamesOutsideTheTld(t *testing.T) {
	dir := t.TempDir()
	writeCA(t, dir)
	t.Setenv("LAIR_HOME", dir)
	t.Setenv("LAIR_TLD", "test")

	if _, err := (&Module{}).GetCertificate(context.Background(), &tls.ClientHelloInfo{ServerName: "example.com"}); err == nil {
		t.Fatal("expected an error outside the TLD")
	}
	if _, err := (&Module{}).GetCertificate(context.Background(), &tls.ClientHelloInfo{}); err == nil {
		t.Fatal("expected an error without a name")
	}
}

func TestLoopback(t *testing.T) {
	for _, local := range []string{"127.0.0.1", "::1"} {
		if !loopback(&net.TCPAddr{IP: net.ParseIP(local)}) {
			t.Fatalf("%s is loopback", local)
		}
	}
	if loopback(&net.TCPAddr{IP: net.ParseIP("10.1.2.3")}) {
		t.Fatal("a LAN address is not loopback")
	}
}
