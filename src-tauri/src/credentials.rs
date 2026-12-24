//! Tokens de login no cofre do sistema (Gerenciador de Credenciais no Windows).
//!
//! O Windows aceita no máximo 2560 bytes por credencial e os tokens da Epic e da
//! Amazon podem passar disso, então o segredo é dividido em partes. A entrada
//! principal guarda só o cabeçalho `partes:bytes`.

use crate::error::{Error, Result};

/// A Arcádia Dev e a Teste têm logins próprios, para não mexer nos da versão normal.
const SERVICE: &str = if cfg!(feature = "dev") {
    "ArcadiaDev"
} else if cfg!(feature = "clean") {
    "ArcadiaTeste"
} else {
    "Arcadia"
};
const PART_BYTES: usize = 2400;

pub trait Vault {
    fn set(&self, name: &str, secret: &[u8]) -> Result<()>;
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>>;
    fn delete(&self, name: &str) -> Result<()>;
}

pub struct SystemVault;

impl Vault for SystemVault {
    fn set(&self, name: &str, secret: &[u8]) -> Result<()> {
        Ok(keyring::Entry::new(SERVICE, name)?.set_secret(secret)?)
    }

    fn get(&self, name: &str) -> Result<Option<Vec<u8>>> {
        match keyring::Entry::new(SERVICE, name)?.get_secret() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn delete(&self, name: &str) -> Result<()> {
        match keyring::Entry::new(SERVICE, name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

fn part_name(key: &str, index: usize) -> String {
    format!("{key}#{index}")
}

fn header(vault: &impl Vault, key: &str) -> Result<Option<(usize, usize)>> {
    let Some(raw) = vault.get(key)? else {
        return Ok(None);
    };
    std::str::from_utf8(&raw)
        .ok()
        .and_then(|text| text.split_once(':'))
        .and_then(|(parts, bytes)| Some((parts.parse().ok()?, bytes.parse().ok()?)))
        .map(Some)
        .ok_or(Error::CorruptCredential)
}

pub fn save(vault: &impl Vault, key: &str, secret: &str) -> Result<()> {
    delete(vault, key)?;
    let parts = secret.as_bytes().chunks(PART_BYTES);
    let count = parts.len();
    for (index, part) in parts.enumerate() {
        vault.set(&part_name(key, index), part)?;
    }
    // Por último: sem cabeçalho, uma gravação interrompida conta como ausente.
    vault.set(key, format!("{count}:{}", secret.len()).as_bytes())
}

pub fn load(vault: &impl Vault, key: &str) -> Result<Option<String>> {
    let Some((parts, bytes)) = header(vault, key)? else {
        return Ok(None);
    };
    let mut secret = Vec::new();
    for index in 0..parts {
        let part = vault
            .get(&part_name(key, index))?
            .ok_or(Error::CorruptCredential)?;
        secret.extend(part);
    }
    if secret.len() != bytes {
        return Err(Error::CorruptCredential);
    }
    String::from_utf8(secret)
        .map(Some)
        .map_err(|_| Error::CorruptCredential)
}

pub fn delete(vault: &impl Vault, key: &str) -> Result<()> {
    vault.delete(key)?;
    // Segue até a primeira parte ausente, para limpar também restos de uma
    // gravação interrompida.
    for index in 0.. {
        let name = part_name(key, index);
        if vault.get(&name)?.is_none() {
            break;
        }
        vault.delete(&name)?;
    }
    Ok(())
}

/// Grava, lê e apaga um segredo de teste maior que o limite do Windows.
pub fn self_test(vault: &impl Vault) -> Result<()> {
    const KEY: &str = "self-test";
    let secret = "arcádia ".repeat(700);
    save(vault, KEY, &secret)?;
    let loaded = load(vault, KEY);
    delete(vault, KEY)?;
    if loaded?.as_deref() == Some(secret.as_str()) && load(vault, KEY)?.is_none() {
        Ok(())
    } else {
        Err(Error::CorruptCredential)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{cell::RefCell, collections::BTreeMap};

    /// Imita o limite do Windows.
    #[derive(Default)]
    pub(crate) struct MemoryVault(RefCell<BTreeMap<String, Vec<u8>>>);

    impl Vault for MemoryVault {
        fn set(&self, name: &str, secret: &[u8]) -> Result<()> {
            assert!(secret.len() <= 2560, "credencial grande demais");
            self.0.borrow_mut().insert(name.into(), secret.into());
            Ok(())
        }
        fn get(&self, name: &str) -> Result<Option<Vec<u8>>> {
            Ok(self.0.borrow().get(name).cloned())
        }
        fn delete(&self, name: &str) -> Result<()> {
            self.0.borrow_mut().remove(name);
            Ok(())
        }
    }

    #[test]
    fn splits_large_secrets_and_cleans_up() {
        let vault = MemoryVault::default();
        let large = "ã".repeat(4000);
        save(&vault, "epic", &large).unwrap();
        assert_eq!(vault.0.borrow().len(), 5);
        assert_eq!(load(&vault, "epic").unwrap().unwrap(), large);

        save(&vault, "epic", "curto").unwrap();
        assert_eq!(vault.0.borrow().len(), 2);
        assert_eq!(load(&vault, "epic").unwrap().unwrap(), "curto");

        delete(&vault, "epic").unwrap();
        assert!(vault.0.borrow().is_empty());
        assert!(load(&vault, "epic").unwrap().is_none());
    }

    #[test]
    fn reports_missing_parts() {
        let vault = MemoryVault::default();
        save(&vault, "gog", &"x".repeat(5000)).unwrap();
        vault.0.borrow_mut().remove("gog#1");
        assert!(matches!(load(&vault, "gog"), Err(Error::CorruptCredential)));
    }

    #[test]
    fn self_test_leaves_nothing_behind() {
        let vault = MemoryVault::default();
        self_test(&vault).unwrap();
        assert!(vault.0.borrow().is_empty());
    }
}
