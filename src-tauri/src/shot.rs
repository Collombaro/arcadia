//! Print do jogo durante uma sessão. Só a janela dele: o resto da tela é da pessoa.

use std::path::Path;

use crate::window;

/// Largura do print guardado.
const WIDTH: u32 = 960;

/// `false` se a janela da frente não for de um dos processos, ou fora do Windows.
pub fn capture(pids: &[u32], file: &Path) -> bool {
    let Some(shot) = window::capture(pids) else {
        return false;
    };
    let (width, height) = (shot.width, shot.height);
    let Some(full) = image::RgbImage::from_raw(width, height, shot.rgb) else {
        return false;
    };
    let small = image::imageops::thumbnail(&full, WIDTH, (WIDTH * height / width).max(1));
    small.save(file).is_ok()
}
