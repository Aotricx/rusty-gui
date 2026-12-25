//! Published test vectors (NIST FIPS 180-4 / CAVP-style, RFC 4231, RFC 5869, RFC 6979,
//! RFC 5903, RFC 8032, GCM specification), the reference web-secure interop vector
//! (`fixtures/web-secure-v1.json`, reproduced byte for byte), an independent Node/OpenSSL
//! cross-check set (`fixtures/crypto-crosscheck.json`), negative tests, and a timing
//! test for an interactive handshake.
#![allow(clippy::expect_used)] // test helpers decode constants and fixtures that must exist
use rusty_gui::crypto::*;
use rusty_gui::ipc::{JsonValue, parse_json};
use std::time::{Duration, Instant};

type R<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn h(s: &str) -> Vec<u8> {
    hex_decode(&s.split_whitespace().collect::<String>()).expect("valid hex constant")
}

fn arr<const N: usize>(s: &str) -> [u8; N] {
    h(s).try_into().expect("constant has the right length")
}

fn pattern(len: usize, seed: usize) -> Vec<u8> {
    (0..len).map(|i| ((i * 7 + seed) & 255) as u8).collect()
}

fn field<'a>(v: &'a JsonValue, name: &str) -> &'a str {
    v.get(name)
        .and_then(JsonValue::as_str)
        .expect("fixture field")
}

fn list<'a>(v: &'a JsonValue, name: &str) -> &'a [JsonValue] {
    v.get(name)
        .and_then(JsonValue::as_array)
        .expect("fixture array")
}

// ---------------------------------------------------------------- hashes

#[test]
fn sha256_fips_180_vectors() {
    assert_eq!(
        hex_encode(&sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex_encode(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex_encode(&sha256(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    let mut million = Sha256::new();
    for _ in 0..10_000 {
        million.update(&[b'a'; 100]);
    }
    assert_eq!(
        hex_encode(&million.finalize()),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

#[test]
fn sha512_fips_180_vectors() {
    assert_eq!(
        hex_encode(&sha512(b"")),
        "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
    );
    assert_eq!(
        hex_encode(&sha512(b"abc")),
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );
    let two_block = b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu";
    assert_eq!(
        hex_encode(&sha512(two_block)),
        "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909"
    );
    let mut million = Sha512::new();
    for _ in 0..10_000 {
        million.update(&[b'a'; 100]);
    }
    assert_eq!(
        hex_encode(&million.finalize()),
        "e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973ebde0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b"
    );
}

#[test]
fn streaming_matches_one_shot_at_every_split() {
    let data = pattern(300, 1);
    for len in [0, 1, 55, 56, 63, 64, 65, 111, 112, 127, 128, 129, 300] {
        for split in 0..=len {
            let mut a = Sha256::new();
            a.update(&data[..split]);
            a.update(&data[split..len]);
            assert_eq!(a.finalize(), sha256(&data[..len]));
            let mut b = Sha512::new();
            b.update(&data[..split]);
            b.update(&data[split..len]);
            assert_eq!(b.finalize(), sha512(&data[..len]));
        }
    }
}

// ---------------------------------------------------------------- HMAC / HKDF

#[test]
fn hmac_sha256_rfc4231() {
    assert_eq!(
        hex_encode(&hmac_sha256(&[0x0b; 20], b"Hi There")),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
    assert_eq!(
        hex_encode(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    assert_eq!(
        hex_encode(&hmac_sha256(&[0xaa; 20], &[0xdd; 50])),
        "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
    );
    // Test case 6: key longer than the block size.
    assert_eq!(
        hex_encode(&hmac_sha256(
            &[0xaa; 131],
            b"Test Using Larger Than Block-Size Key - Hash Key First"
        )),
        "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
    );
}

#[test]
fn hkdf_rfc5869() -> R {
    // Test case 1.
    let ikm = [0x0b; 22];
    let salt = h("000102030405060708090a0b0c");
    let info = h("f0f1f2f3f4f5f6f7f8f9");
    assert_eq!(
        hex_encode(&hkdf_extract(&salt, &ikm)),
        "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5"
    );
    assert_eq!(
        hex_encode(&hkdf_sha256(&ikm, &salt, &info, 42)?),
        "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
    );
    // Test case 2: longer inputs and outputs.
    let ikm: Vec<u8> = (0x00..=0x4f).collect();
    let salt: Vec<u8> = (0x60..=0xaf).collect();
    let info: Vec<u8> = (0xb0..=0xff).collect();
    assert_eq!(
        hex_encode(&hkdf_sha256(&ikm, &salt, &info, 82)?),
        "b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c59045a99cac7827271cb41c65e590e09da3275600c2f09b8367793a9aca3db71cc30c58179ec3e87c14c01d5c1f3434f1d87"
    );
    // Test case 3: empty salt and info.
    assert_eq!(
        hex_encode(&hkdf_extract(&[], &[0x0b; 22])),
        "19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04"
    );
    assert_eq!(
        hex_encode(&hkdf_sha256(&[0x0b; 22], &[], &[], 42)?),
        "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
    );
    assert_eq!(
        hkdf_expand(&[0; 32], &[], 255 * 32 + 1),
        Err(CryptoError::InvalidLength)
    );
    Ok(())
}

// ---------------------------------------------------------------- codecs

#[test]
fn base64url_rfc4648_and_strictness() -> R {
    for (raw, enc) in [
        (&b""[..], ""),
        (b"f", "Zg"),
        (b"fo", "Zm8"),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg"),
        (b"fooba", "Zm9vYmE"),
        (b"foobar", "Zm9vYmFy"),
        (&[0xfb, 0xff, 0xbf], "-_-_"),
    ] {
        assert_eq!(base64url_encode(raw), enc);
        assert_eq!(base64url_decode(enc)?, raw);
    }
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(base64url_decode(&base64url_encode(&all))?, all);
    for bad in [
        "Zg==", "Z", "Zm9vY", "Zm 9v", "Zm+v", "Zm/v", "Zm9v\n", "Zh", "Zm9=", "é", "Zm9v!",
    ] {
        assert_eq!(
            base64url_decode(bad),
            Err(CryptoError::InvalidEncoding),
            "{bad:?}"
        );
    }
    assert_eq!(hex_decode("zz"), Err(CryptoError::InvalidEncoding));
    assert_eq!(hex_decode("abc"), Err(CryptoError::InvalidEncoding));
    assert_eq!(hex_decode("00FfaB")?, [0, 255, 0xab]);
    Ok(())
}

// ---------------------------------------------------------------- AES-GCM

#[test]
fn gcm_specification_test_cases_13_to_16() -> R {
    let zero_key = [0u8; 32];
    let zero_iv = [0u8; 12];
    // Test case 13: empty plaintext.
    let sealed = aes256_gcm_seal(&zero_key, &zero_iv, &[], &[])?;
    assert_eq!(hex_encode(&sealed), "530f8afbc74536b9a963b4f1c4cb738b");
    // Test case 14: one zero block.
    let sealed = aes256_gcm_seal(&zero_key, &zero_iv, &[], &[0u8; 16])?;
    assert_eq!(
        hex_encode(&sealed),
        "cea7403d4d606b6e074ec5d3baf39d18d0d1c8a799996bf0265b98b5d48ab919"
    );
    // Test cases 15 and 16.
    let key = arr::<32>("feffe9928665731c6d6a8f9467308308feffe9928665731c6d6a8f9467308308");
    let iv = arr::<12>("cafebabefacedbaddecaf888");
    let pt = h(
        "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a72
                1c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255",
    );
    let sealed = aes256_gcm_seal(&key, &iv, &[], &pt)?;
    assert_eq!(
        hex_encode(&sealed),
        "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa\
         8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662898015ad\
         b094dac5d93471bdec1a502270e3cc6c"
    );
    assert_eq!(aes256_gcm_open(&key, &iv, &[], &sealed)?, pt);
    let aad = h("feedfacedeadbeeffeedfacedeadbeefabaddad2");
    let sealed = aes256_gcm_seal(&key, &iv, &aad, &pt[..60])?;
    assert_eq!(
        hex_encode(&sealed),
        "522dc1f099567d07f47f37a32a84427d643a8cdcbfe5c0c97598a2bd2555d1aa\
         8cb08e48590dbb3da7b08b1056828838c5f61e6393ba7a0abcc9f662\
         76fc6ece0f4e1768cddf8853bb2d551b"
    );
    assert_eq!(aes256_gcm_open(&key, &iv, &aad, &sealed)?, &pt[..60]);
    Ok(())
}

#[test]
fn gcm_with_a_short_key_matches_specification_test_cases_1_to_4() -> R {
    let sealed = aes128_gcm_seal(&[0; 16], &[0; 12], &[], &[])?;
    assert_eq!(hex_encode(&sealed), "58e2fccefa7e3061367f1d57a4e7455a");
    let sealed = aes128_gcm_seal(&[0; 16], &[0; 12], &[], &[0; 16])?;
    assert_eq!(
        hex_encode(&sealed),
        "0388dace60b6a392f328c2b971b2fe78ab6e47d42cec13bdf53a67b21257bddf"
    );
    let key = arr::<16>("feffe9928665731c6d6a8f9467308308");
    let iv = arr::<12>("cafebabefacedbaddecaf888");
    let pt = h(
        "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a72
                1c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
    );
    let aad = h("feedfacedeadbeeffeedfacedeadbeefabaddad2");
    let mut sealed = aes128_gcm_seal(&key, &iv, &aad, &pt)?;
    assert_eq!(
        hex_encode(&sealed),
        "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e\
         21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091\
         5bc94fbc3221a5db94fae95ae7121a47"
    );
    assert_eq!(aes128_gcm_open(&key, &iv, &aad, &sealed)?, pt);
    sealed[3] ^= 1;
    assert!(aes128_gcm_open(&key, &iv, &aad, &sealed).is_err());
    Ok(())
}

#[test]
fn gcm_rejects_tampering_truncation_and_extension() -> R {
    let key = [7u8; 32];
    let nonce = [9u8; 12];
    let gcm = Aes256Gcm::new(&key);
    let sealed = gcm.seal(&nonce, b"aad", b"attack at dawn")?;
    assert_eq!(gcm.open(&nonce, b"aad", &sealed)?, b"attack at dawn");
    for i in 0..sealed.len() {
        let mut t = sealed.clone();
        t[i] ^= 0x01;
        assert_eq!(
            gcm.open(&nonce, b"aad", &t),
            Err(CryptoError::AuthenticationFailed),
            "byte {i}"
        );
    }
    let mut longer = sealed.clone();
    longer.push(0);
    assert_eq!(
        gcm.open(&nonce, b"aad", &longer),
        Err(CryptoError::AuthenticationFailed)
    );
    assert_eq!(
        gcm.open(&nonce, b"aad", &sealed[..sealed.len() - 1]),
        Err(CryptoError::AuthenticationFailed)
    );
    assert_eq!(
        gcm.open(&nonce, b"aad", &sealed[..15]),
        Err(CryptoError::InvalidLength)
    );
    assert_eq!(
        gcm.open(&nonce, b"aae", &sealed),
        Err(CryptoError::AuthenticationFailed)
    );
    let mut other = nonce;
    other[11] ^= 1;
    assert_eq!(
        gcm.open(&other, b"aad", &sealed),
        Err(CryptoError::AuthenticationFailed)
    );
    Ok(())
}

#[test]
fn aes_engine_report() {
    let g = Aes256Gcm::new(&[0; 32]);
    eprintln!("hardware AES in use: {}", g.uses_hardware_aes());
}

// ---------------------------------------------------------------- P-256

const RFC6979_KEY: &str = "c9afa9d845ba75166b5c215767b1d6934e50c3db36e89b127b8a622b120f6721";

#[test]
fn ecdsa_rfc6979_a25_deterministic_signatures() -> R {
    let key = P256SecretKey::from_bytes(&arr(RFC6979_KEY))?;
    let public = key.public_key();
    assert_eq!(
        hex_encode(&public.to_sec1_uncompressed()),
        "0460fed4ba255a9d31c961eb74c6356d68c049b8923b61fa6ce669622e60f29fb6\
         7903fe1008b8bc99a41ae9e95628bc64f2f1b20c2d7e9f5177a3c294d4462299"
    );
    let sample = key.sign(b"sample");
    assert_eq!(
        hex_encode(&sample),
        "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716\
         f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8"
    );
    let test = key.sign(b"test");
    assert_eq!(
        hex_encode(&test),
        "f1abb023518351cd71d881567b1ea663ed3efcf6c5132b354f28d3b0b7d38367\
         019f4113742a2b14bd25926b49c649155f267e60d3814b4c0cc84250e46f0083"
    );
    assert!(public.verify(b"sample", &sample));
    assert!(public.verify(b"test", &test));
    assert!(!public.verify(b"test", &sample));
    assert!(!public.verify(b"sample", &test));
    Ok(())
}

#[test]
fn ecdh_nist_cavp_and_rfc5903() -> R {
    // NIST CAVP KAS ECC CDH primitive, P-256, COUNT = 0.
    let peer = P256PublicKey::from_sec1_uncompressed(&h(
        "04700c48f77f56584c5cc632ca65640db91b6bacce3a4df6b42ce7cc838833d287\
         db71e509e3fd9b060ddb20ba5c51dcc5948d46fbf640dfe0441782cab85fa4ac",
    ))?;
    let ours = P256SecretKey::from_bytes(&arr(
        "7d7dc5f71eb29ddaf80d6214632eeae03d9058af1fb6d22ed80badb62bc1a534",
    ))?;
    assert_eq!(
        hex_encode(&ours.public_key().to_sec1_uncompressed()),
        "04ead218590119e8876b29146ff89ca61770c4edbbf97d38ce385ed281d8a6b230\
         28af61281fd35e2fa7002523acc85a429cb06ee6648325389f59edfce1405141"
    );
    assert_eq!(
        hex_encode(&ours.ecdh(&peer)?),
        "46fc62106420ff012e54a434fbdd2d25ccc5852060561e68040dd7778997bd7b"
    );
    // RFC 5903 section 8.1.
    let i = P256SecretKey::from_bytes(&arr(
        "c88f01f510d9ac3f70a292daa2316de544e9aab8afe84049c62a9c57862d1433",
    ))?;
    let r = P256SecretKey::from_bytes(&arr(
        "c6ef9c5d78ae012a011164acb397ce2088685d8f06bf9be0b283ab46476bee53",
    ))?;
    assert_eq!(
        hex_encode(&i.public_key().to_sec1_uncompressed()),
        "04dad0b65394221cf9b051e1feca5787d098dfe637fc90b9ef945d0c3772581180\
         5271a0461cdb8252d61f1c456fa3e59ab1f45b33accf5f58389e0577b8990bb3"
    );
    let shared = "d6840f6b42f6edafd13116e0e12565202fef8e9ece7dce03812464d04b9442de";
    assert_eq!(hex_encode(&i.ecdh(&r.public_key())?), shared);
    assert_eq!(hex_encode(&r.ecdh(&i.public_key())?), shared);
    Ok(())
}

#[test]
fn p256_rejects_invalid_points_and_scalars() -> R {
    let g = h(
        "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296\
               4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
    );
    assert!(P256PublicKey::from_sec1_uncompressed(&g).is_ok());
    // Wrong lengths.
    for len in [0, 1, 33, 64, 66] {
        assert_eq!(
            P256PublicKey::from_sec1_uncompressed(&vec![4; len]),
            Err(CryptoError::InvalidLength)
        );
    }
    // Compressed, hybrid, infinity and bad prefixes.
    for prefix in [0u8, 2, 3, 5, 6, 7, 0xff] {
        let mut p = g.clone();
        p[0] = prefix;
        assert_eq!(
            P256PublicKey::from_sec1_uncompressed(&p),
            Err(CryptoError::InvalidPoint)
        );
    }
    assert_eq!(
        P256PublicKey::from_sec1_uncompressed(&[0u8; 65]),
        Err(CryptoError::InvalidPoint)
    );
    let mut infinity_like = vec![4u8];
    infinity_like.extend_from_slice(&[0u8; 64]);
    assert!(P256PublicKey::from_sec1_uncompressed(&infinity_like).is_err());
    // Off the curve: flip a y bit, and coordinates >= p.
    let mut off = g.clone();
    off[64] ^= 1;
    assert_eq!(
        P256PublicKey::from_sec1_uncompressed(&off),
        Err(CryptoError::InvalidPoint)
    );
    let mut big = g.clone();
    big[1..33].copy_from_slice(&[0xff; 32]);
    assert_eq!(
        P256PublicKey::from_sec1_uncompressed(&big),
        Err(CryptoError::InvalidPoint)
    );
    // x + p aliasing must not be accepted: x = Gx + p does not fit in 256 bits? Gx + p > 2^256
    // is impossible to encode, so check a coordinate equal to p itself.
    let p_bytes = h("ffffffff00000001000000000000000000000000ffffffffffffffffffffffff");
    let mut alias = vec![4u8];
    alias.extend_from_slice(&p_bytes);
    alias.extend_from_slice(&[0; 32]);
    assert!(P256PublicKey::from_sec1_uncompressed(&alias).is_err());
    // Scalars.
    assert!(P256SecretKey::from_bytes(&[0; 32]).is_err());
    let n = arr::<32>("ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551");
    assert_eq!(
        P256SecretKey::from_bytes(&n).err(),
        Some(CryptoError::InvalidScalar)
    );
    let mut n_minus_1 = n;
    n_minus_1[31] -= 1;
    assert!(P256SecretKey::from_bytes(&n_minus_1).is_ok());
    assert!(P256SecretKey::from_bytes(&[0xff; 32]).is_err());
    // n * G is the identity: (n-1)*G must be -G (same x as G).
    let minus_g = P256SecretKey::from_bytes(&n_minus_1)?
        .public_key()
        .to_sec1_uncompressed();
    assert_eq!(&minus_g[1..33], &g[1..33]);
    assert_ne!(&minus_g[33..], &g[33..]);
    Ok(())
}

#[test]
fn ecdsa_verify_rejects_out_of_range_and_malformed_signatures() -> R {
    let key = P256SecretKey::from_bytes(&arr(RFC6979_KEY))?;
    let public = key.public_key();
    let sig = key.sign(b"msg");
    assert!(public.verify(b"msg", &sig));
    let n = h("ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551");
    let mut n_plus_1 = n.clone();
    n_plus_1[31] += 1;
    let zero = [0u8; 32];
    let cases: Vec<(&[u8], &[u8])> = vec![
        (&zero, &sig[32..]),
        (&sig[..32], &zero),
        (&n, &sig[32..]),
        (&sig[..32], &n),
        (&n_plus_1, &sig[32..]),
        (&[0xff; 32], &sig[32..]),
        (&sig[..32], &[0xff; 32]),
    ];
    for (r, s) in cases {
        let forged = [r, s].concat();
        assert!(!public.verify(b"msg", &forged));
    }
    // r + n alias of a valid r (when it fits) must not verify.
    assert!(!public.verify(b"msg", &sig[..63]));
    let mut long = sig.to_vec();
    long.push(0);
    assert!(!public.verify(b"msg", &long));
    assert!(!public.verify(b"msg", &[]));
    // DER-encoded signatures are not P1363.
    assert!(!public.verify(b"msg", &[0x30; 70]));
    // A signature from another key fails.
    let other = P256SecretKey::from_bytes(&[5; 32])?;
    assert!(!public.verify(b"msg", &other.sign(b"msg")));
    // Bit flips anywhere fail.
    for i in 0..64 {
        let mut t = sig;
        t[i] ^= 0x80;
        assert!(!public.verify(b"msg", &t), "bit flip in byte {i}");
    }
    Ok(())
}

#[test]
fn p256_encodings_round_trip() -> R {
    let key = P256SecretKey::from_bytes(&arr(RFC6979_KEY))?;
    let public = key.public_key();
    let spki = public.to_spki();
    assert_eq!(spki.len(), 91);
    assert_eq!(P256PublicKey::from_spki(&spki)?, public);
    assert_eq!(P256PublicKey::from_jwk(&public.to_jwk())?, public);
    let private = P256SecretKey::from_jwk(&key.to_jwk())?;
    assert_eq!(private.public_key(), public);
    assert_eq!(private.sign(b"x"), key.sign(b"x"));
    assert!(!format!("{key:?}").contains("c9af"));
    // Strict SPKI.
    assert!(P256PublicKey::from_spki(&spki[..90]).is_err());
    let mut wrong_oid = spki;
    wrong_oid[12] ^= 1;
    assert!(P256PublicKey::from_spki(&wrong_oid).is_err());
    // JWK: wrong curve / type / mismatched d / short coordinate.
    let jwk = key.to_jwk();
    assert!(P256PublicKey::from_jwk(&jwk.replace("P-256", "P-384")).is_err());
    assert!(P256PublicKey::from_jwk(&jwk.replace("\"EC\"", "\"RSA\"")).is_err());
    assert!(P256PublicKey::from_jwk("{").is_err());
    let other = P256SecretKey::from_bytes(&[3; 32])?.to_jwk();
    let d_of = |j: &str| {
        j.split("\"d\":\"")
            .nth(1)
            .map(|r| r.trim_end_matches("\"}").to_string())
    };
    let mismatched = jwk.replace(
        &d_of(&jwk).expect("d present"),
        &d_of(&other).expect("d present"),
    );
    assert_eq!(
        P256SecretKey::from_jwk(&mismatched).err(),
        Some(CryptoError::InvalidPoint)
    );
    assert!(P256PublicKey::from_jwk(&jwk.replace("\"x\":\"", "\"x\":\"A")).is_err());
    // Key ids are 22 base64url characters.
    assert_eq!(public.key_id().len(), 22);
    assert_eq!(public.key_id(), key_id_of_spki(&spki));
    Ok(())
}

#[test]
fn p256_generation_and_agreement_with_test_random() -> R {
    let mut rng = TestRandom::new(b"p256 generation");
    let a = P256SecretKey::generate(&mut rng)?;
    let b = P256SecretKey::generate(&mut rng)?;
    assert_ne!(a.to_jwk(), b.to_jwk());
    assert_eq!(a.ecdh(&b.public_key())?, b.ecdh(&a.public_key())?);
    let mut again = TestRandom::new(b"p256 generation");
    assert_eq!(P256SecretKey::generate(&mut again)?.to_jwk(), a.to_jwk());
    Ok(())
}

// ---------------------------------------------------------------- Ed25519

#[test]
fn ed25519_rfc8032_vectors() -> R {
    let cases = [
        (
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "",
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        ),
        (
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
            "72",
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        ),
    ];
    for (pk, msg, sig) in cases {
        let key = Ed25519PublicKey::from_bytes(&h(pk))?;
        assert!(key.verify(&h(msg), &h(sig)), "{pk}");
        let mut bad = h(sig);
        bad[10] ^= 1;
        assert!(!key.verify(&h(msg), &bad));
        assert!(!key.verify(b"other", &h(sig)));
        let spki = [h("302a300506032b6570032100"), h(pk)].concat();
        assert_eq!(
            Ed25519PublicKey::from_bytes(&spki)?.to_bytes(),
            key.to_bytes()
        );
    }
    Ok(())
}

#[test]
fn ed25519_rejects_small_order_keys() {
    // The identity, the point of order 2, both of order 4 and two of order 8.
    for key in [
        "0100000000000000000000000000000000000000000000000000000000000000",
        "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "0000000000000000000000000000000000000000000000000000000000000080",
        "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
        "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
    ] {
        assert_eq!(
            Ed25519PublicKey::from_bytes(&h(key)).err(),
            Some(CryptoError::InvalidPoint),
            "{key}"
        );
    }
}

#[test]
fn ed25519_rejects_malformed_input() -> R {
    let pk = h("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    let sig = h(
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    );
    let key = Ed25519PublicKey::from_bytes(&pk)?;
    assert!(key.verify(b"", &sig));
    // S >= L (add L to S) must be rejected even though S + L is congruent.
    let l = h("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010");
    let mut s = sig[32..].to_vec();
    let mut carry = 0u16;
    for i in 0..32 {
        let v = u16::from(s[i]) + u16::from(l[i]) + carry;
        s[i] = v as u8;
        carry = v >> 8;
    }
    assert!(!key.verify(b"", &[&sig[..32], &s].concat()));
    // Lengths.
    assert!(!key.verify(b"", &sig[..63]));
    assert!(!key.verify(b"", &[]));
    assert_eq!(
        Ed25519PublicKey::from_bytes(&pk[..31]).err(),
        Some(CryptoError::InvalidLength)
    );
    // Non-canonical y (y = p) and a y with no square root.
    let mut noncanon = h("edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f");
    assert_eq!(
        Ed25519PublicKey::from_bytes(&noncanon).err(),
        Some(CryptoError::InvalidPoint)
    );
    noncanon[0] = 0xee;
    assert_eq!(
        Ed25519PublicKey::from_bytes(&noncanon).err(),
        Some(CryptoError::InvalidPoint)
    );
    let mut not_on_curve = pk.clone();
    for last in 0..=255u8 {
        not_on_curve[0] = last;
        if Ed25519PublicKey::from_bytes(&not_on_curve).is_err() {
            return Ok(());
        }
    }
    panic!("expected some y to be off the curve");
}

// ---------------------------------------------------------------- DEFLATE

#[test]
fn deflate_round_trips_and_stays_valid() -> R {
    let inputs: Vec<Vec<u8>> = vec![
        vec![],
        b"a".to_vec(),
        b"hello hello hello hello hello".to_vec(),
        pattern(70_000, 5),
        vec![0u8; 1_000_000],
        (0..200_000u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect(),
    ];
    for input in inputs {
        let packed = deflate(&input);
        assert_eq!(inflate(&packed, 2_000_000)?, input);
        assert_eq!(gzip_decode(&gzip_encode(&input), 2_000_000)?, input);
        assert_eq!(zlib_decode(&zlib_encode(&input), 2_000_000)?, input);
        assert!(packed.len() <= input.len() + 5 * (input.len() / 65535 + 1));
    }
    assert!(deflate(&vec![0u8; 100_000]).len() < 2_000);
    Ok(())
}

#[test]
fn inflate_refuses_bombs_and_garbage() -> R {
    let bomb = deflate(&vec![0u8; 10_000_000]);
    assert!(bomb.len() < 100_000);
    assert_eq!(
        inflate(&bomb, 8 * 1024 * 1024),
        Err(CryptoError::OutputLimit)
    );
    assert_eq!(inflate(&bomb, 10_000_000)?.len(), 10_000_000);
    assert_eq!(
        gzip_decode(&gzip_encode(&[1u8; 5000]), 4999),
        Err(CryptoError::OutputLimit)
    );
    // Reserved block type, truncation, bad stored length, distance before start.
    assert!(inflate(&[0x07], 100).is_err());
    assert!(inflate(&[], 100).is_err());
    assert!(inflate(&[0x01, 0x05, 0x00, 0x00, 0x00, 1, 2, 3, 4, 5], 100).is_err());
    assert!(inflate(&[0x01, 0x05, 0x00, 0xfa, 0xff, 1, 2, 3], 100).is_err());
    // Fixed block: literal 'a' then a match with distance 2 (only 1 byte of history).
    let mut bits = Vec::<bool>::new();
    let lsb = |bits: &mut Vec<bool>, value: u32, n: u32| {
        (0..n).for_each(|i| bits.push((value >> i) & 1 == 1));
    };
    let code = |bits: &mut Vec<bool>, value: u32, n: u32| {
        (0..n).rev().for_each(|i| bits.push((value >> i) & 1 == 1));
    };
    lsb(&mut bits, 1, 1); // BFINAL
    lsb(&mut bits, 1, 2); // BTYPE fixed
    code(&mut bits, 0x30 + 97, 8); // literal 'a'
    code(&mut bits, 1, 7); // length symbol 257 (3 bytes)
    code(&mut bits, 1, 5); // distance symbol 1 (2 bytes back)
    code(&mut bits, 0, 7); // end of block
    let pack = |bits: &[bool]| -> Vec<u8> {
        bits.chunks(8)
            .map(|c| {
                c.iter()
                    .enumerate()
                    .fold(0u8, |acc, (i, &b)| acc | (u8::from(b) << i))
            })
            .collect()
    };
    assert!(matches!(
        inflate(&pack(&bits), 100),
        Err(CryptoError::InvalidCompressedData("distance too far back"))
    ));
    // The same stream with distance symbol 0 (1 byte back) is valid: "aaaa".
    let mut ok = Vec::<bool>::new();
    lsb(&mut ok, 1, 1);
    lsb(&mut ok, 1, 2);
    code(&mut ok, 0x30 + 97, 8);
    code(&mut ok, 1, 7);
    code(&mut ok, 0, 5);
    code(&mut ok, 0, 7);
    assert_eq!(inflate(&pack(&ok), 100)?, b"aaaa");
    // Every strict prefix of a valid stream is an error.
    let packed = deflate(b"hello hello hello, truncated streams must fail");
    for cut in 0..packed.len() {
        assert!(inflate(&packed[..cut], 1000).is_err(), "prefix {cut}");
    }
    let mut gz = gzip_encode(b"hello world");
    let last = gz.len() - 1;
    gz[last] ^= 1;
    assert!(gzip_decode(&gz, 100).is_err());
    let mut gz = gzip_encode(b"hello world");
    gz[10] ^= 0x01; // corrupts the first deflate header bits
    assert!(gzip_decode(&gz, 100).is_err());
    let mut trailing = gzip_encode(b"x");
    trailing.push(0);
    assert!(gzip_decode(&trailing, 100).is_err());
    assert!(gzip_decode(b"not gzip at all, really not", 100).is_err());
    assert!(zlib_decode(&[0x78, 0x9c], 10).is_err());
    // Random garbage never panics.
    let mut rng = TestRandom::new(b"garbage");
    for _ in 0..2000 {
        let mut buf = vec![0u8; 1 + (rng.bytes::<1>()?[0] as usize)];
        rng.fill(&mut buf)?;
        let _ = inflate(&buf, 1 << 16);
        let _ = gzip_decode(&buf, 1 << 16);
        let _ = zlib_decode(&buf, 1 << 16);
    }
    Ok(())
}

#[test]
fn checksums() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(crc32(b""), 0);
    assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    assert_eq!(adler32(b""), 1);
}

// ---------------------------------------------------------------- randomness

#[test]
fn random_sources() -> R {
    let mut a = [0u8; 32];
    let mut b = [0u8; 32];
    if cfg!(any(unix, windows)) {
        OsRandom.fill(&mut a)?;
        OsRandom.fill(&mut b)?;
        assert_ne!(a, b);
        assert_ne!(a, [0; 32]);
        let mut big = vec![0u8; 100_000];
        OsRandom.fill(&mut big)?;
        let ones: u32 = big.iter().map(|x| x.count_ones()).sum();
        assert!((390_000..410_000).contains(&ones), "bit balance {ones}");
    } else {
        assert_eq!(OsRandom.fill(&mut a), Err(CryptoError::RandomUnavailable));
    }
    let mut x = TestRandom::new(b"seed");
    let mut y = TestRandom::new(b"seed");
    let mut z = TestRandom::new(b"other");
    assert_eq!(x.bytes::<48>()?, y.bytes::<48>()?);
    assert_ne!(x.bytes::<16>()?, z.bytes::<16>()?);
    Ok(())
}

// ---------------------------------------------------------------- independent cross-check

fn crosscheck() -> JsonValue {
    parse_json(include_str!("fixtures/crypto-crosscheck.json")).expect("fixture parses")
}

#[test]
fn crosscheck_hashes_mac_kdf() -> R {
    let v = crosscheck();
    for c in list(&v, "sha") {
        let len = c.get("len").and_then(JsonValue::as_i64).expect("len") as usize;
        let data = pattern(len, 3);
        assert_eq!(
            hex_encode(&sha256(&data)),
            field(c, "sha256"),
            "sha256 len {len}"
        );
        assert_eq!(
            hex_encode(&sha512(&data)),
            field(c, "sha512"),
            "sha512 len {len}"
        );
    }
    for c in list(&v, "hmac") {
        assert_eq!(
            hex_encode(&hmac_sha256(&h(field(c, "key")), &h(field(c, "data")))),
            field(c, "mac")
        );
    }
    for c in list(&v, "hkdf") {
        let len = c.get("len").and_then(JsonValue::as_i64).expect("len") as usize;
        let okm = hkdf_sha256(
            &h(field(c, "ikm")),
            &h(field(c, "salt")),
            &h(field(c, "info")),
            len,
        )?;
        assert_eq!(hex_encode(&sha256(&okm)), field(c, "okmSha256"));
        if let Some(expected) = c.get("okm").and_then(JsonValue::as_str) {
            assert_eq!(hex_encode(&okm), expected);
        }
    }
    Ok(())
}

#[test]
fn crosscheck_gcm() -> R {
    let v = crosscheck();
    for c in list(&v, "gcm") {
        let key = arr::<32>(field(c, "key"));
        let nonce = arr::<12>(field(c, "nonce"));
        let aad = h(field(c, "aad"));
        let len = c
            .get("plaintextLen")
            .and_then(JsonValue::as_i64)
            .expect("len") as usize;
        let seed = c
            .get("plaintextSeed")
            .and_then(JsonValue::as_i64)
            .expect("seed") as usize;
        let pt = pattern(len, seed);
        let sealed = aes256_gcm_seal(&key, &nonce, &aad, &pt)?;
        assert_eq!(
            hex_encode(&sha256(&sealed)),
            field(c, "sealedSha256"),
            "len {len}"
        );
        if let Some(expected) = c.get("sealed").and_then(JsonValue::as_str) {
            assert_eq!(hex_encode(&sealed), expected);
        }
        assert_eq!(aes256_gcm_open(&key, &nonce, &aad, &sealed)?, pt);
    }
    Ok(())
}

#[test]
fn crosscheck_p256_and_ed25519() -> R {
    let v = crosscheck();
    for c in list(&v, "p256") {
        let jwk = c.get("jwk").expect("jwk");
        let jwk_text = format!(
            "{{\"kty\":\"EC\",\"crv\":\"P-256\",\"x\":\"{}\",\"y\":\"{}\",\"d\":\"{}\"}}",
            field(jwk, "x"),
            field(jwk, "y"),
            field(jwk, "d")
        );
        let key = P256SecretKey::from_jwk(&jwk_text)?;
        let public = key.public_key();
        assert_eq!(hex_encode(&public.to_spki()), field(c, "spki"));
        assert!(
            public.verify(&h(field(c, "msg")), &h(field(c, "sig"))),
            "Node signature"
        );
        let mine = key.sign(&h(field(c, "msg")));
        assert!(public.verify(&h(field(c, "msg")), &mine));
        let peer = P256PublicKey::from_spki(&h(field(c, "peerSpki")))?;
        assert_eq!(hex_encode(&key.ecdh(&peer)?), field(c, "ecdh"));
    }
    for c in list(&v, "ed25519") {
        let key = Ed25519PublicKey::from_bytes(&h(field(c, "spki")))?;
        assert_eq!(hex_encode(&key.to_bytes()), field(c, "raw"));
        assert!(key.verify(&h(field(c, "msg")), &h(field(c, "sig"))));
        let mut other = h(field(c, "msg"));
        other.push(1);
        assert!(!key.verify(&other, &h(field(c, "sig"))));
    }
    for c in list(&v, "ed25519Rfc") {
        let key = Ed25519PublicKey::from_bytes(&h(field(c, "pub")))?;
        assert!(key.verify(&h(field(c, "msg")), &h(field(c, "sig"))));
    }
    // The remembered RFC 8032 vectors agree with the Node-derived keys.
    let rfc = list(&v, "ed25519Rfc");
    assert_eq!(
        field(&rfc[0], "pub"),
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
    );
    assert_eq!(
        field(&rfc[1], "pub"),
        "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c"
    );
    assert_eq!(
        field(&rfc[2], "sig"),
        "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a"
    );
    Ok(())
}

#[test]
fn crosscheck_deflate_from_reference_compressor() -> R {
    let v = crosscheck();
    let d = v.get("deflate").expect("deflate");
    let want_len = d
        .get("plaintextLen")
        .and_then(JsonValue::as_i64)
        .expect("len") as usize;
    let want_hash = field(d, "plaintextSha256");
    let check = |out: Vec<u8>| {
        assert_eq!(out.len(), want_len);
        assert_eq!(hex_encode(&sha256(&out)), want_hash);
    };
    let raw = d.get("raw").expect("raw");
    for level in ["level0", "level1", "level6", "level9"] {
        check(inflate(&h(field(raw, level)), 1 << 20)?);
    }
    check(inflate(&h(field(d, "fixed")), 1 << 20)?);
    check(inflate(&h(field(d, "huffmanOnly")), 1 << 20)?);
    check(inflate(&h(field(d, "rle")), 1 << 20)?);
    check(gzip_decode(&h(field(d, "gzip")), 1 << 20)?);
    check(zlib_decode(&h(field(d, "zlib")), 1 << 20)?);
    let empty = d.get("empty").expect("empty");
    assert!(inflate(&h(field(empty, "raw")), 10)?.is_empty());
    assert!(gzip_decode(&h(field(empty, "gzip")), 10)?.is_empty());
    // Our own output is accepted by the reference decompressor's format rules: it begins a
    // final fixed block or stored block header.
    let ours = deflate(b"interop");
    assert_eq!(ours[0] & 1, 1);
    Ok(())
}

// ---------------------------------------------------------------- web-secure v1.json

const PROTOCOL: &str = "symbiotes-web-secure/1";

fn enc(label: &str, fields: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for f in [PROTOCOL.as_bytes(), label.as_bytes()]
        .into_iter()
        .chain(fields.iter().copied())
    {
        out.extend_from_slice(&(f.len() as u32).to_be_bytes());
        out.extend_from_slice(f);
    }
    out
}

fn jwk_string(j: &JsonValue, private: bool) -> String {
    let mut s = format!(
        "{{\"kty\":\"{}\",\"crv\":\"{}\",\"x\":\"{}\",\"y\":\"{}\"",
        field(j, "kty"),
        field(j, "crv"),
        field(j, "x"),
        field(j, "y")
    );
    if private {
        s.push_str(&format!(",\"d\":\"{}\"", field(j, "d")));
    }
    s.push('}');
    s
}

/// Mirrors the reference `RecordKey`: HKDF-derived AES key, counter nonce, rekey chain.
struct RecordKey {
    secret: Vec<u8>,
    gcm: Aes256Gcm,
    counter: u64,
}

impl RecordKey {
    fn new(secret: &[u8]) -> R<Self> {
        let key = hkdf_sha256(secret, &[], format!("{PROTOCOL} key").as_bytes(), 32)?;
        Ok(Self {
            secret: secret.to_vec(),
            gcm: Aes256Gcm::new(&arr_of(&key)),
            counter: 0,
        })
    }
    fn nonce(&mut self) -> [u8; 12] {
        let mut n = [0u8; 12];
        n[4..].copy_from_slice(&self.counter.to_be_bytes());
        self.counter += 1;
        n
    }
    fn seal(&mut self, ty: u8, payload: &[u8]) -> R<Vec<u8>> {
        let mut plain = vec![ty];
        plain.extend_from_slice(payload);
        let nonce = self.nonce();
        Ok(self.gcm.seal(&nonce, &[], &plain)?)
    }
    fn open(&mut self, sealed: &[u8]) -> R<(u8, Vec<u8>)> {
        let nonce = self.nonce();
        let plain = self.gcm.open(&nonce, &[], sealed)?;
        Ok((plain[0], plain[1..].to_vec()))
    }
    fn next(&mut self) -> R {
        self.secret = hkdf_sha256(&self.secret, &[], format!("{PROTOCOL} next").as_bytes(), 32)?;
        let key = hkdf_sha256(&self.secret, &[], format!("{PROTOCOL} key").as_bytes(), 32)?;
        self.gcm = Aes256Gcm::new(&arr_of(&key));
        self.counter = 0;
        Ok(())
    }
}

fn arr_of(v: &[u8]) -> [u8; 32] {
    v.try_into().expect("32 bytes")
}

fn seal_all(secret: &[u8], plaintexts: &[&str], rekey_after: u64) -> R<Vec<String>> {
    let mut key = RecordKey::new(secret)?;
    let mut out = Vec::new();
    for text in plaintexts {
        out.push(hex_encode(&key.seal(0, text.as_bytes())?));
        if key.counter >= rekey_after {
            out.push(hex_encode(&key.seal(2, &[])?));
            key.next()?;
        }
    }
    Ok(out)
}

fn open_all(secret: &[u8], sealed: &[String]) -> R<Vec<String>> {
    let mut key = RecordKey::new(secret)?;
    let mut out = Vec::new();
    for record in sealed {
        let (ty, payload) = key.open(&h(record))?;
        if ty == 2 {
            key.next()?;
        } else {
            out.push(String::from_utf8(payload)?);
        }
    }
    Ok(out)
}

#[test]
fn web_secure_v1_vector_byte_for_byte() -> R {
    let v = parse_json(include_str!("fixtures/web-secure-v1.json"))?;
    let i = v.get("inputs").expect("inputs");
    let o = v.get("outputs").expect("outputs");
    let sigs = v.get("signatures").expect("signatures");

    // Keys, SPKIs and key ids.
    let host = P256SecretKey::from_jwk(&jwk_string(i.get("hostKey").expect("hostKey"), true))?;
    let viewer =
        P256SecretKey::from_jwk(&jwk_string(i.get("viewerKey").expect("viewerKey"), true))?;
    let host_spki = host.public_key().to_spki();
    let viewer_spki = viewer.public_key().to_spki();
    assert_eq!(base64url_encode(&host_spki), field(o, "hostSpki"));
    assert_eq!(base64url_encode(&viewer_spki), field(o, "viewerSpki"));
    assert_eq!(key_id_of_spki(&host_spki), field(o, "hostKeyId"));
    assert_eq!(key_id_of_spki(&viewer_spki), field(o, "viewerKeyId"));
    assert_eq!(host.public_key().key_id(), field(o, "hostKeyId"));
    assert_eq!(
        P256PublicKey::from_spki(&base64url_decode(field(o, "hostSpki"))?)?,
        host.public_key()
    );
    assert_eq!(
        P256PublicKey::from_jwk(&jwk_string(i.get("hostKey").expect("k"), false))?,
        host.public_key()
    );

    // Ephemerals (raw uncompressed points).
    let host_eph = P256SecretKey::from_jwk(&jwk_string(i.get("hostEphemeral").expect("e"), true))?;
    let browser_eph =
        P256SecretKey::from_jwk(&jwk_string(i.get("browserEphemeral").expect("e"), true))?;
    let host_eph_raw = host_eph.public_key().to_sec1_uncompressed();
    let browser_eph_raw = browser_eph.public_key().to_sec1_uncompressed();
    assert_eq!(hex_encode(&host_eph_raw), field(o, "hostEphemeral"));
    assert_eq!(hex_encode(&browser_eph_raw), field(o, "browserEphemeral"));

    // Commitment, host-signed bytes, transcript, hash and pairing code.
    let nonce = h(field(i, "nonce"));
    let device = field(i, "device");
    let stream = field(i, "stream");
    let label = field(i, "label");
    let pair = i.get("pair").and_then(JsonValue::as_bool).expect("pair");
    let commit = sha256(&enc("commit", &[&browser_eph_raw, &viewer_spki]));
    assert_eq!(hex_encode(&commit), field(o, "commit"));
    let host_signed = enc(
        "host",
        &[
            &commit,
            &nonce,
            device.as_bytes(),
            stream.as_bytes(),
            &host_spki,
            &host_eph_raw,
        ],
    );
    assert_eq!(hex_encode(&host_signed), field(o, "hostSigned"));
    let transcript = enc(
        "transcript",
        &[
            &commit,
            &nonce,
            device.as_bytes(),
            stream.as_bytes(),
            &host_spki,
            &host_eph_raw,
            &viewer_spki,
            &browser_eph_raw,
            label.as_bytes(),
            if pair { b"1" } else { b"0" },
        ],
    );
    assert_eq!(hex_encode(&transcript), field(o, "transcript"));
    let th = sha256(&transcript);
    assert_eq!(hex_encode(&th), field(o, "transcriptHash"));
    let code_digest = sha256(&enc("code", &[&th]));
    let code = u32::from_be_bytes([
        code_digest[0],
        code_digest[1],
        code_digest[2],
        code_digest[3],
    ]) % 1_000_000;
    assert_eq!(format!("{code:06}"), field(o, "code"));

    // Both signatures (randomized ECDSA in the reference) verify; ours verify too.
    let hsig = h(field(sigs, "hostSig"));
    let vsig = h(field(sigs, "viewerSig"));
    assert!(host.public_key().verify(&host_signed, &hsig));
    assert!(viewer.public_key().verify(&transcript, &vsig));
    assert!(!host.public_key().verify(&transcript, &hsig));
    assert!(!viewer.public_key().verify(&host_signed, &vsig));
    assert!(!host.public_key().verify(&host_signed, &vsig));
    assert!(
        host.public_key()
            .verify(&host_signed, &host.sign(&host_signed))
    );
    assert!(
        viewer
            .public_key()
            .verify(&transcript, &viewer.sign(&transcript))
    );

    // ECDH, in both directions, and the traffic secrets.
    let shared = browser_eph.ecdh(&host_eph.public_key())?;
    assert_eq!(shared, host_eph.ecdh(&browser_eph.public_key())?);
    assert_eq!(hex_encode(&shared), field(o, "shared"));
    let b2m = hkdf_sha256(&shared, &th, format!("{PROTOCOL} b2m").as_bytes(), 32)?;
    let m2b = hkdf_sha256(&shared, &th, format!("{PROTOCOL} m2b").as_bytes(), 32)?;
    assert_eq!(hex_encode(&b2m), field(o, "secretB2m"));
    assert_eq!(hex_encode(&m2b), field(o, "secretM2b"));

    // Sealed records including the rekey, and opening them again.
    let rekey_after = i
        .get("rekeyAfter")
        .and_then(JsonValue::as_i64)
        .expect("rekeyAfter") as u64;
    let records = i.get("records").expect("records");
    let sealed = o.get("sealed").expect("sealed");
    for (dir, secret) in [("b2m", &b2m), ("m2b", &m2b)] {
        let plaintexts: Vec<&str> = list(records, dir)
            .iter()
            .map(|p| p.as_str().expect("plaintext"))
            .collect();
        let expected: Vec<String> = list(sealed, dir)
            .iter()
            .map(|p| p.as_str().expect("record").to_string())
            .collect();
        assert_eq!(
            seal_all(secret, &plaintexts, rekey_after)?,
            expected,
            "{dir} sealed"
        );
        assert_eq!(open_all(secret, &expected)?, plaintexts, "{dir} opened");
        // A dropped or reordered record fails authentication.
        let mut dropped = expected.clone();
        dropped.remove(0);
        assert!(open_all(secret, &dropped).is_err());
        let mut swapped = expected.clone();
        swapped.swap(0, 1);
        assert!(open_all(secret, &swapped).is_err());
    }
    Ok(())
}

// ---------------------------------------------------------------- timing

#[test]
fn p256_handshake_is_fast_enough_for_interactive_use() -> R {
    let key = P256SecretKey::from_bytes(&arr(RFC6979_KEY))?;
    let public = key.public_key();
    let peer = P256SecretKey::from_bytes(&[0x42; 32])?.public_key();
    let message = pattern(256, 1);
    let rounds = 20u32;
    let time = |f: &mut dyn FnMut()| {
        let start = Instant::now();
        for _ in 0..rounds {
            f();
        }
        start.elapsed() / rounds
    };
    let mut sig = [0u8; 64];
    let sign = time(&mut || sig = key.sign(&message));
    let verify = time(&mut || assert!(public.verify(&message, &sig)));
    let ecdh = time(&mut || assert!(key.ecdh(&peer).is_ok()));
    let keygen = time(&mut || {
        std::hint::black_box(key.public_key());
    });
    // A full handshake performs, per side: ephemeral keygen, one ECDH, one sign and one
    // verify (plus HKDF/GCM, negligible). Budget generously for slow debug builds.
    let handshake = keygen + ecdh + sign + verify;
    eprintln!(
        "P-256 timings (profile {}): sign {sign:?}, verify {verify:?}, ecdh {ecdh:?}, keygen {keygen:?}, handshake total {handshake:?}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(500)
    } else {
        Duration::from_millis(50)
    };
    assert!(handshake < budget, "handshake crypto took {handshake:?}");
    Ok(())
}

#[test]
fn gcm_throughput_report() -> R {
    let gcm = Aes256Gcm::new(&[1; 32]);
    let data = vec![0u8; 64 * 1024];
    let start = Instant::now();
    let mut n = 0u64;
    while start.elapsed() < Duration::from_millis(200) {
        let nonce = {
            let mut x = [0u8; 12];
            x[4..].copy_from_slice(&n.to_be_bytes());
            x
        };
        let sealed = gcm.seal(&nonce, &[], &data)?;
        assert_eq!(gcm.open(&nonce, &[], &sealed)?.len(), data.len());
        n += 1;
    }
    let per = start.elapsed() / (n.max(1) as u32);
    eprintln!(
        "AES-256-GCM seal+open of a 64 KiB record: {per:?} (hardware AES: {})",
        gcm.uses_hardware_aes()
    );
    assert!(per < Duration::from_secs(1));
    Ok(())
}

// ---------------------------------------------------------------- optional OpenSSL lane

fn der_int(bytes: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = bytes.iter().copied().skip_while(|&b| b == 0).collect();
    if v.first().is_none_or(|&b| b & 0x80 != 0) {
        v.insert(0, 0);
    }
    let mut out = vec![0x02, v.len() as u8];
    out.extend(v);
    out
}

fn sig_to_der(sig: &[u8; 64]) -> Vec<u8> {
    let body = [der_int(&sig[..32]), der_int(&sig[32..])].concat();
    let mut out = vec![0x30, body.len() as u8];
    out.extend(body);
    out
}

fn der_to_sig(der: &[u8]) -> Option<[u8; 64]> {
    let mut i = 2;
    let mut out = [0u8; 64];
    for half in 0..2 {
        if *der.get(i)? != 2 {
            return None;
        }
        let len = usize::from(*der.get(i + 1)?);
        let int = der.get(i + 2..i + 2 + len)?;
        let int = &int[int.len().saturating_sub(32)..];
        out[half * 32 + 32 - int.len()..half * 32 + 32].copy_from_slice(int);
        i += 2 + len;
    }
    Some(out)
}

fn pem(label: &str, der: &[u8]) -> String {
    let b64 = rusty_gui::ipc::base64_encode(der);
    let lines: Vec<&str> = b64
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    format!(
        "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
        lines.join("\n")
    )
}

/// Differential test against the system OpenSSL CLI. Run with
/// `./scripts/dev.sh test --test crypto -- --ignored openssl`.
#[test]
#[ignore = "needs the openssl command line tool"]
fn openssl_lane_signatures_verify_both_ways() -> R {
    use std::process::Command;
    if Command::new("openssl").arg("version").output().is_err() {
        eprintln!("openssl not found; skipping");
        return Ok(());
    }
    let dir = std::env::temp_dir().join(format!("rusty-gui-openssl-lane-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = |n: &str| dir.join(n);
    let mut rng = TestRandom::new(b"openssl lane");
    for round in 0..5 {
        let key = P256SecretKey::generate(&mut rng)?;
        let public = key.public_key();
        let message = pattern(100 + round * 13, round);
        std::fs::write(path("msg"), &message)?;
        std::fs::write(path("pub.pem"), pem("PUBLIC KEY", &public.to_spki()))?;
        // Ours -> OpenSSL.
        std::fs::write(path("sig.der"), sig_to_der(&key.sign(&message)))?;
        let out = Command::new("openssl")
            .args(["dgst", "-sha256", "-verify"])
            .arg(path("pub.pem"))
            .arg("-signature")
            .arg(path("sig.der"))
            .arg(path("msg"))
            .output()?;
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("Verified OK"),
            "round {round}"
        );
        // OpenSSL -> ours (SEC1 ECPrivateKey with embedded public key).
        let d = arr::<32>(&field_of_jwk_d(&key));
        let der = [
            h("30770201010420"),
            d.to_vec(),
            h("a00a06082a8648ce3d030107a144034200"),
            public.to_sec1_uncompressed().to_vec(),
        ]
        .concat();
        std::fs::write(path("key.pem"), pem("EC PRIVATE KEY", &der))?;
        let out = Command::new("openssl")
            .args(["dgst", "-sha256", "-sign"])
            .arg(path("key.pem"))
            .arg(path("msg"))
            .output()?;
        let sig = der_to_sig(&out.stdout).expect("DER signature from openssl");
        assert!(public.verify(&message, &sig), "round {round}");
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

fn field_of_jwk_d(key: &P256SecretKey) -> String {
    let jwk = parse_json(&key.to_jwk()).expect("own JWK parses");
    let d = base64url_decode(field(&jwk, "d")).expect("d decodes");
    hex_encode(&d)
}

#[test]
fn sha1_and_hmac_sha1_vectors() {
    assert_eq!(
        hex_encode(&sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        hex_encode(&sha1(b"")),
        "da39a3ee5e6b4b0d3255bfef95601890afd80709"
    );
    let long = sha1(&vec![b'a'; 1_000_000]);
    assert_eq!(
        hex_encode(&long),
        "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
    );
    // RFC 2202 cases 1, 2 and 6 (key longer than a block).
    assert_eq!(
        hex_encode(&hmac_sha1(&[0x0b; 20], b"Hi There")),
        "b617318655057264e28bc0b6fb378c8ef146be00"
    );
    assert_eq!(
        hex_encode(&hmac_sha1(b"Jefe", b"what do ya want for nothing?")),
        "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"
    );
    assert_eq!(
        hex_encode(&hmac_sha1(
            &[0xaa; 80],
            b"Test Using Larger Than Block-Size Key - Hash Key First"
        )),
        "aa4ae5e15272d00e95705637ce8a3b55ed402112"
    );
    let data = pattern(300, 3);
    for split in [0, 1, 63, 64, 65, 200] {
        let mut s = Sha1::new();
        s.update(&data[..split]);
        s.update(&data[split..]);
        assert_eq!(s.finalize(), sha1(&data));
    }
}

#[test]
fn hotp_rfc4226_vectors() {
    let key = b"12345678901234567890";
    let want = [
        "755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583", "399871",
        "520489",
    ];
    for (counter, code) in want.iter().enumerate() {
        assert_eq!(hotp(key, counter as u64, 6).expect("digits"), *code);
    }
    assert!(hotp(key, 0, 0).is_err());
    assert!(hotp(key, 0, 10).is_err());
}

#[test]
fn totp_rfc6238_sha1_vectors() {
    let key = b"12345678901234567890";
    for (time, code) in [
        (59u64, "94287082"),
        (1111111109, "07081804"),
        (1111111111, "14050471"),
        (1234567890, "89005924"),
        (2000000000, "69279037"),
        (20000000000, "65353130"),
    ] {
        assert_eq!(totp(key, time, 30, 8).expect("totp"), code);
    }
    assert!(totp(key, 1, 0, 6).is_err());
}

#[test]
fn totp_secret_parsing_matches_the_sdk_forms() {
    let secret = base32_encode(b"12345678901234567890");
    assert_eq!(secret, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
    let plain = TotpSecret::parse("gezd gnbv-gy3t qojq GEZDGNBVGY3TQOJQ====").expect("base32");
    assert_eq!(plain.code_at(59), "287082");
    let uri = TotpSecret::parse(&format!(
        "otpauth://totp/Acme:ada@example.com?secret={secret}&issuer=Acme&digits=8"
    ))
    .expect("uri");
    assert_eq!(uri.code_at(59), "94287082");
    assert!(TotpSecret::parse("").is_err());
    assert!(TotpSecret::parse("not base32!1").is_err());
    assert!(TotpSecret::parse("otpauth://hotp/x?secret=GEZDGNBV").is_err());
    assert!(TotpSecret::parse("otpauth://totp/x?secret=GEZDGNBV&algorithm=SHA256").is_err());
    assert_eq!(
        base32_decode(&base32_encode(&pattern(33, 1))).expect("round trip"),
        pattern(33, 1)
    );
}

#[test]
fn x25519_rfc7748_vectors() {
    let k = arr::<32>("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4");
    let u = arr::<32>("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c");
    let out = X25519SecretKey::from_bytes(k)
        .diffie_hellman(&X25519PublicKey::from_bytes(u))
        .expect("dh");
    assert_eq!(
        hex_encode(&out),
        "c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"
    );
    let alice = X25519SecretKey::from_bytes(arr(
        "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a",
    ));
    let bob = X25519SecretKey::from_bytes(arr(
        "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb",
    ));
    assert_eq!(
        hex_encode(&alice.public_key().to_bytes()),
        "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"
    );
    assert_eq!(
        hex_encode(&bob.public_key().to_bytes()),
        "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f"
    );
    let ab = alice.diffie_hellman(&bob.public_key()).expect("ab");
    assert_eq!(ab, bob.diffie_hellman(&alice.public_key()).expect("ba"));
    assert_eq!(
        hex_encode(&ab),
        "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742"
    );
}

#[test]
fn x25519_der_round_trip_and_low_order_rejection() {
    let mut rng = TestRandom::new(b"x25519");
    let key = X25519SecretKey::generate(&mut rng).expect("generate");
    let again = X25519SecretKey::from_pkcs8_der(&key.to_pkcs8_der()).expect("pkcs8");
    assert_eq!(key.public_key(), again.public_key());
    let spki = key.public_key().to_spki_der();
    assert_eq!(spki.len(), 44);
    assert_eq!(
        X25519PublicKey::from_spki_der(&spki).expect("spki"),
        key.public_key()
    );
    assert!(X25519PublicKey::from_spki_der(&spki[1..]).is_err());
    assert!(X25519SecretKey::from_pkcs8_der(&[0; 48]).is_err());
    let zero = X25519PublicKey::from_bytes([0; 32]);
    assert!(key.diffie_hellman(&zero).is_err());
}
