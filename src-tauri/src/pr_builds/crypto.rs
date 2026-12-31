//! Abre o zip do artefato e decifra o `build.enc` que o workflow cifrou para este pedido.

use std::io::{Cursor, Read};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

const MAGIC: &[u8] = b"ARC1";
const INFO: &[u8] = b"arcadia-teste-build-v1";
/// Começo, chave efêmera, nonce e tag.
const OVERHEAD: usize = 4 + 32 + 12 + 16;

/// Um par novo para um pedido: a chave privada e a pública.
pub fn new_keys() -> Option<([u8; 32], [u8; 32])> {
    let mut private = [0; 32];
    getrandom::fill(&mut private).ok()?;
    let public = PublicKey::from(&StaticSecret::from(private));
    Some((private, public.to_bytes()))
}

/// O `build.enc` de dentro do zip, lido em memória. Nenhum caminho é extraído.
pub fn unzip(bytes: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    if archive.len() != 1 {
        return None;
    }
    let file = archive.by_index(0).ok()?;
    if file.name().ok()? != "build.enc" {
        return None;
    }
    let mut content = Vec::new();
    // Não confia no tamanho declarado.
    file.take(limit as u64 + 1).read_to_end(&mut content).ok()?;
    (content.len() <= limit).then_some(content)
}

/// `None` se não foi cifrado para esta chave, este PR e este commit.
pub fn decrypt(data: &[u8], private: [u8; 32], pr: u32, sha: &str) -> Option<Vec<u8>> {
    if data.len() < OVERHEAD {
        return None;
    }
    let data = data.strip_prefix(MAGIC)?;
    let (ephemeral, data) = data.split_first_chunk::<32>()?;
    let (nonce, encrypted) = data.split_first_chunk::<12>()?;
    let private = StaticSecret::from(private);
    let secret = private.diffie_hellman(&PublicKey::from(*ephemeral));
    // Uma chave efêmera de ordem baixa daria um segredo que qualquer um calcula.
    if !secret.was_contributory() {
        return None;
    }
    let salt = [&ephemeral[..], PublicKey::from(&private).as_bytes()].concat();
    let mut key = [0; 32];
    Hkdf::<Sha256>::new(Some(&salt), secret.as_bytes())
        .expand(INFO, &mut key)
        .ok()?;
    let aad = format!("{pr}:{sha}");
    Aes256Gcm::new_from_slice(&key)
        .ok()?
        .decrypt(
            &Nonce::from(*nonce),
            Payload {
                msg: encrypted,
                aad: aad.as_bytes(),
            },
        )
        .ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    pub(crate) struct Sample {
        pub private: [u8; 32],
        pub public: [u8; 32],
        pub pr: u32,
        pub sha: String,
        pub plaintext: String,
        pub encrypted: Vec<u8>,
    }

    /// O exemplo cifrado pelo mesmo código do workflow.
    pub(crate) fn sample() -> Sample {
        let json: serde_json::Value =
            serde_json::from_str(include_str!("../../testdata/pr-build.json")).unwrap();
        let text = |name: &str| json[name].as_str().unwrap().to_owned();
        let bytes = |name: &str| STANDARD.decode(text(name)).unwrap();
        Sample {
            private: bytes("privateKey").try_into().unwrap(),
            public: bytes("publicKey").try_into().unwrap(),
            pr: text("pr").parse().unwrap(),
            sha: text("sha"),
            plaintext: text("plaintext"),
            encrypted: bytes("encrypted"),
        }
    }

    pub(crate) fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn decrypts_the_workflow_sample() {
        let s = sample();
        let plain = decrypt(&s.encrypted, s.private, s.pr, &s.sha).unwrap();
        assert_eq!(plain, s.plaintext.as_bytes());
        assert_eq!(plain, b"instalador de teste");
        assert_eq!(
            PublicKey::from(&StaticSecret::from(s.private)).to_bytes(),
            s.public
        );
    }

    #[test]
    fn refuses_anything_that_does_not_match() {
        let s = sample();
        for at in [0, 10, 40, 50, s.encrypted.len() - 1] {
            let mut broken = s.encrypted.clone();
            broken[at] ^= 1;
            assert!(decrypt(&broken, s.private, s.pr, &s.sha).is_none(), "{at}");
        }
        assert!(decrypt(&s.encrypted, s.private, 35, &s.sha).is_none());
        let (other, _) = new_keys().unwrap();
        assert!(decrypt(&s.encrypted, other, s.pr, &s.sha).is_none());
        assert!(decrypt(&s.encrypted[..63], s.private, s.pr, &s.sha).is_none());
        let mut start = s.encrypted.clone();
        start[..4].copy_from_slice(b"ARC2");
        assert!(decrypt(&start, s.private, s.pr, &s.sha).is_none());
        // Chave efêmera nula: segredo nulo.
        let mut null = s.encrypted.clone();
        null[4..36].fill(0);
        assert!(decrypt(&null, s.private, s.pr, &s.sha).is_none());
    }

    #[test]
    fn takes_only_the_build_from_the_zip() {
        let good = zipped(&[("build.enc", b"abc")]);
        assert_eq!(unzip(&good, 3).unwrap(), b"abc");
        assert!(unzip(&good, 2).is_none());
        let two = zipped(&[("build.enc", b"abc"), ("outro", b"x")]);
        assert!(unzip(&two, 100).is_none());
        assert!(unzip(&zipped(&[("../build.enc", b"abc")]), 100).is_none());
        assert!(unzip(&good[..good.len() - 10], 100).is_none());
    }
}
