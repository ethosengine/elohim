import { expect } from '@open-wc/testing';
import { parseFederatedIdentifier, resolveGatewayToDoorwayUrl } from './federated-identifier.js';

// ─── parseFederatedIdentifier ────────────────────────────────────────────────

describe('parseFederatedIdentifier', () => {
  it('parses a well-formed identifier', () => {
    const result = parseFederatedIdentifier('matthew@alpha.elohim.host');
    expect(result.ok).to.be.true;
    if (result.ok) {
      expect(result.value.username).to.equal('matthew');
      expect(result.value.gatewayDomain).to.equal('alpha.elohim.host');
      expect(result.value.identifier).to.equal('matthew@alpha.elohim.host');
    }
  });

  it('strips a leading @ before parsing', () => {
    const result = parseFederatedIdentifier('@matthew@alpha.elohim.host');
    expect(result.ok).to.be.true;
    if (result.ok) {
      expect(result.value.username).to.equal('matthew');
      expect(result.value.gatewayDomain).to.equal('alpha.elohim.host');
    }
  });

  it('trims surrounding whitespace', () => {
    const result = parseFederatedIdentifier('  matthew@alpha.elohim.host  ');
    expect(result.ok).to.be.true;
    if (result.ok) {
      expect(result.value.username).to.equal('matthew');
      expect(result.value.gatewayDomain).to.equal('alpha.elohim.host');
    }
  });

  it('uses the last @ as separator for email-like local-parts', () => {
    const result = parseFederatedIdentifier('user@email.com@gateway.host');
    expect(result.ok).to.be.true;
    if (result.ok) {
      expect(result.value.username).to.equal('user@email.com');
      expect(result.value.gatewayDomain).to.equal('gateway.host');
    }
  });

  it('rejects an identifier with no @ sign', () => {
    const result = parseFederatedIdentifier('nope');
    expect(result.ok).to.be.false;
    if (!result.ok) expect(result.reason).to.equal('no-at-sign');
  });

  it('rejects an empty string', () => {
    const result = parseFederatedIdentifier('');
    expect(result.ok).to.be.false;
    if (!result.ok) expect(result.reason).to.equal('no-at-sign');
  });

  it('rejects an identifier with an empty local-part (@gateway.host)', () => {
    // Leading @ is stripped first, leaving "gateway.host" — no remaining @,
    // so the outcome is no-at-sign (not empty-local).
    const result = parseFederatedIdentifier('@gateway.host');
    expect(result.ok).to.be.false;
    if (!result.ok) expect(result.reason).to.equal('no-at-sign');
  });

  it('rejects an identifier with an empty gateway (user@)', () => {
    const result = parseFederatedIdentifier('user@');
    expect(result.ok).to.be.false;
    if (!result.ok) expect(result.reason).to.equal('empty-gateway');
  });

  it('rejects a bare @ sign', () => {
    // Leading @ is stripped first, leaving "" — no remaining @, so no-at-sign.
    const result = parseFederatedIdentifier('@');
    expect(result.ok).to.be.false;
    if (!result.ok) expect(result.reason).to.equal('no-at-sign');
  });
});

// ─── resolveGatewayToDoorwayUrl ─────────────────────────────────────────────

// A typed host must never become the origin a password is sent to: only a doorway
// that is already known, by its own host or by what it declares, is ever returned.
describe('resolveGatewayToDoorwayUrl', () => {
  const custom = { url: 'https://doorway-custom.example.com', id: 'custom' };

  for (const host of [
    'staging.elohim.host',
    'elohim.host',
    'doorway-alpha.elohim.host',
    'x.evil.tld',
  ]) {
    it(`invents no doorway for an unknown host (${host})`, () => {
      const refused = { ok: false, reason: 'unknown-gateway' };
      expect(resolveGatewayToDoorwayUrl(host, [])).to.deep.equal(refused);
      expect(resolveGatewayToDoorwayUrl(host)).to.deep.equal(refused);
    });
  }

  it('finds a known doorway by its own host', () => {
    expect(resolveGatewayToDoorwayUrl('Doorway-Custom.example.com', [custom])).to.deep.equal({
      ok: true,
      doorway: custom,
    });
  });

  it('finds a known doorway by the host it declares, and not by a likeness in its address', () => {
    expect(resolveGatewayToDoorwayUrl('custom.example.com', [custom]).ok).to.be.false;
    const declared = { ...custom, gatewayDomain: 'custom.example.com' };
    expect(resolveGatewayToDoorwayUrl('custom.example.com', [declared])).to.deep.equal({
      ok: true,
      doorway: custom,
    });
    expect(resolveGatewayToDoorwayUrl('custom.example.com.evil.tld', [declared]).ok).to.be.false;
  });
});
