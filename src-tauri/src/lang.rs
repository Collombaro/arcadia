//! O idioma escolhido na interface, para o que o motor do app escreve fora dela
//! e para o que ele pede às lojas. Os textos da interface ficam em `src/lib/`.

use std::sync::atomic::{AtomicU8, Ordering};

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(language: &str) {
    let index = match language {
        "en" => 1,
        "es" => 2,
        _ => 0,
    };
    CURRENT.store(index, Ordering::Relaxed);
}

pub fn pick<'a>(pt: &'a str, en: &'a str, es: &'a str) -> &'a str {
    match CURRENT.load(Ordering::Relaxed) {
        1 => en,
        2 => es,
        _ => pt,
    }
}

/// Nome do idioma na Steam.
pub fn steam() -> &'static str {
    pick("brazilian", "english", "spanish")
}

pub fn tag() -> &'static str {
    pick("pt-BR", "en-US", "es-ES")
}
