// Regenerates tests/fixtures/crypto-crosscheck.json with Node's OpenSSL-backed crypto
// and zlib, as an independent oracle for tests/crypto.rs. Not used at build time:
//   node tests/fixtures/crypto-crosscheck.mjs > tests/fixtures/crypto-crosscheck.json
import crypto from 'node:crypto';
import zlib from 'node:zlib';

const hex = (b) => Buffer.from(b).toString('hex');
const pattern = (len, seed = 3) => Buffer.from(Array.from({ length: len }, (_, i) => (i * 7 + seed) & 255));
const out = {};

out.sha = [0, 1, 3, 55, 56, 57, 63, 64, 65, 111, 112, 113, 119, 120, 127, 128, 129, 200, 1000].map((len) => ({
  len,
  sha256: hex(crypto.createHash('sha256').update(pattern(len)).digest()),
  sha512: hex(crypto.createHash('sha512').update(pattern(len)).digest()),
}));

out.hmac = [0, 1, 20, 64, 65, 131, 200].map((klen) => {
  const key = pattern(klen, 9);
  const data = pattern(77, 5);
  return { key: hex(key), data: hex(data), mac: hex(crypto.createHmac('sha256', key).update(data).digest()) };
});

out.hkdf = [
  [32, 32, 0, 42], [22, 0, 10, 82], [64, 13, 100, 8160], [1, 5, 1, 1], [40, 0, 0, 33],
].map(([ik, sl, il, len]) => {
  const ikm = pattern(ik, 1), salt = pattern(sl, 2), info = pattern(il, 4);
  const okm = Buffer.from(crypto.hkdfSync('sha256', ikm, salt, info, len));
  return { ikm: hex(ikm), salt: hex(salt), info: hex(info), len, okm: len > 200 ? undefined : hex(okm), okmSha256: hex(crypto.createHash('sha256').update(okm).digest()) };
});

out.gcm = [[0, 0], [1, 0], [15, 5], [16, 16], [17, 1], [31, 20], [32, 33], [33, 0], [100, 13], [1000, 64], [65536, 7]].map(([pl, al], n) => {
  const key = pattern(32, 20 + n), nonce = pattern(12, 40 + n), aad = pattern(al, 60 + n), pt = pattern(pl, 80 + n);
  const c = crypto.createCipheriv('aes-256-gcm', key, nonce, { authTagLength: 16 });
  c.setAAD(aad);
  const ct = Buffer.concat([c.update(pt), c.final()]);
  const sealed = Buffer.concat([ct, c.getAuthTag()]);
  return { key: hex(key), nonce: hex(nonce), aad: hex(aad), plaintextLen: pl, plaintextSeed: 80 + n, sealed: pl > 2000 ? undefined : hex(sealed), sealedSha256: hex(crypto.createHash('sha256').update(sealed).digest()) };
});

const ec = (n) => {
  const { privateKey, publicKey } = crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' });
  return { priv: privateKey, pub: publicKey, jwk: privateKey.export({ format: 'jwk' }), spki: publicKey.export({ format: 'der', type: 'spki' }) };
};
const keys = Array.from({ length: 6 }, ec);
out.p256 = keys.map((k, n) => {
  const peer = keys[(n + 1) % keys.length];
  const msg = pattern(10 + n * 37, 100 + n);
  const sig = crypto.sign('sha256', msg, { key: k.priv, dsaEncoding: 'ieee-p1363' });
  const shared = crypto.diffieHellman({ privateKey: k.priv, publicKey: peer.pub });
  return {
    jwk: k.jwk, spki: hex(k.spki), msg: hex(msg), sig: hex(sig),
    peerSpki: hex(peer.spki), ecdh: hex(shared),
  };
});

out.ed25519 = Array.from({ length: 6 }, (_, n) => {
  const { privateKey, publicKey } = crypto.generateKeyPairSync('ed25519');
  const msg = pattern(n * 41, 7 + n);
  const spki = publicKey.export({ format: 'der', type: 'spki' });
  return { spki: hex(spki), raw: hex(spki.subarray(12)), msg: hex(msg), sig: hex(crypto.sign(null, msg, privateKey)) };
});
// RFC 8032 secret keys re-derived through Node to cross-check remembered constants.
out.ed25519Rfc = ['9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60', '4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb', 'c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7'].map((seed, i) => {
  const pkcs8 = Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.from(seed, 'hex')]);
  const priv = crypto.createPrivateKey({ key: pkcs8, format: 'der', type: 'pkcs8' });
  const pub = crypto.createPublicKey(priv);
  const msg = [Buffer.alloc(0), Buffer.from('72', 'hex'), Buffer.from('af82', 'hex')][i];
  return { seed, pub: hex(pub.export({ format: 'der', type: 'spki' }).subarray(12)), msg: hex(msg), sig: hex(crypto.sign(null, msg, priv)) };
});

const text = (n) => Buffer.from(Array.from({ length: n }, (_, i) => 'the quick brown fox jumps over the lazy dog; pack my box with five dozen liquor jugs. '.charCodeAt((i * (1 + (i >> 9))) % 85)));
const mixed = Buffer.concat([text(1500), pattern(300, 11), Buffer.alloc(400, 0x61), text(700)]);
out.deflate = {
  plaintextSha256: hex(crypto.createHash('sha256').update(mixed).digest()),
  plaintextLen: mixed.length,
  raw: Object.fromEntries([0, 1, 6, 9].map((l) => [`level${l}`, hex(zlib.deflateRawSync(mixed, { level: l }))])),
  fixed: hex(zlib.deflateRawSync(mixed, { strategy: zlib.constants.Z_FIXED })),
  huffmanOnly: hex(zlib.deflateRawSync(mixed, { strategy: zlib.constants.Z_HUFFMAN_ONLY })),
  rle: hex(zlib.deflateRawSync(mixed, { strategy: zlib.constants.Z_RLE })),
  gzip: hex(zlib.gzipSync(mixed)),
  zlib: hex(zlib.deflateSync(mixed)),
  empty: { raw: hex(zlib.deflateRawSync(Buffer.alloc(0))), gzip: hex(zlib.gzipSync(Buffer.alloc(0))) },
};
console.log(JSON.stringify(out, null, 1));
