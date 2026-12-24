//! Janelas de outros programas: trazer a do jogo para a frente e fotografar só ela.

/// Traz para a frente a maior janela de um dos processos. `false` se não houver.
#[cfg(not(windows))]
pub fn focus(_pids: &[u32]) -> bool {
    false
}

/// Uma foto em RGB.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Shot {
    /// Um jogo que ignora a escala do Windows desenha menor do que a janela aparece na
    /// tela, e o resto da foto vem preto. `scale` é a escala dele dividida pela do
    /// monitor. Só corta quando o resto é mesmo preto.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn trim(self, scale: f64) -> Shot {
        let part = |side: u32| ((f64::from(side) * scale).ceil() as u32).clamp(1, side);
        let (width, height) = (part(self.width), part(self.height));
        let row = self.width as usize * 3;
        let (kept, rows) = (width as usize * 3, height as usize);
        let dark = |bytes: &[u8]| bytes.iter().all(|&byte| byte < 8);
        let empty = self
            .rgb
            .chunks_exact(row)
            .enumerate()
            .all(|(y, line)| dark(if y < rows { &line[kept..] } else { line }));
        if (width, height) == (self.width, self.height) || !empty {
            return self;
        }
        let rgb = self.rgb.chunks_exact(row).take(rows);
        Shot {
            width,
            height,
            rgb: rgb.flat_map(|line| &line[..kept]).copied().collect(),
        }
    }
}

/// O que a janela da frente mostra, se ela for de um dos processos.
#[cfg(not(windows))]
pub fn capture(_pids: &[u32]) -> Option<Shot> {
    None
}

#[cfg(windows)]
pub use windows::{capture, focus};

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use windows_sys::core::BOOL;

    use super::Shot;

    struct Search<'a> {
        pids: &'a [u32],
        best: Option<(HWND, i64)>,
    }

    fn owner(window: HWND) -> u32 {
        let mut pid = 0;
        // SAFETY: a função aceita qualquer valor e só escreve em `pid`.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        pid
    }

    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` é o `Search` que `focus` mantém vivo durante a busca.
        let search = unsafe { &mut *(data as *mut Search) };
        // SAFETY: as três consultas aceitam uma janela que acabou de fechar.
        let area = unsafe {
            let mut rect: RECT = std::mem::zeroed();
            let shown = IsWindowVisible(window) != 0 && GetWindowRect(window, &mut rect) != 0;
            // Minimizada, a janela mede quase nada, mas ainda é a do jogo.
            match shown {
                true if IsIconic(window) != 0 => 1,
                true => i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top),
                false => 0,
            }
        };
        if area > 0
            && search.pids.contains(&owner(window))
            && search.best.is_none_or(|(_, best)| area > best)
        {
            search.best = Some((window, area));
        }
        1
    }

    pub fn focus(pids: &[u32]) -> bool {
        let mut search = Search { pids, best: None };
        // SAFETY: `search` vive até o fim da chamada, que é síncrona.
        unsafe {
            EnumWindows(Some(visit), &mut search as *mut Search as LPARAM);
            let Some((window, _)) = search.best else {
                return false;
            };
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window) != 0
        }
    }

    pub fn capture(pids: &[u32]) -> Option<Shot> {
        // SAFETY: não recebe nada e pode devolver nulo, que não tem dono.
        let window = unsafe { GetForegroundWindow() };
        if !pids.contains(&owner(window)) {
            return None;
        }
        let printed = copy(window, |memory, _, _| {
            // SAFETY: as duas alças são válidas dentro de `copy`.
            unsafe {
                PrintWindow(
                    window,
                    memory,
                    PW_CLIENTONLY | PW_RENDERFULLCONTENT as PRINT_WINDOW_FLAGS,
                ) != 0
            }
        })
        .map(|shot| shot.trim(scale(window)));
        // Alguns jogos devolvem uma janela preta. Copiar da tela só vale quando o jogo
        // ocupa o monitor todo: assim não há outra janela para sair na foto.
        printed.or_else(|| {
            let corner = covers_monitor(window)?;
            copy(window, |memory, width, height| {
                // SAFETY: a tela é liberada logo depois da cópia.
                unsafe {
                    let screen = GetDC(std::ptr::null_mut());
                    let copied = BitBlt(
                        memory, 0, 0, width, height, screen, corner.x, corner.y, SRCCOPY,
                    );
                    ReleaseDC(std::ptr::null_mut(), screen);
                    copied != 0
                }
            })
        })
    }

    /// A escala em que o jogo desenha, dividida pela do monitor em que ele está.
    fn scale(window: HWND) -> f64 {
        let (mut across, mut down) = (0, 0);
        // SAFETY: as funções aceitam uma janela que fechou e só escrevem nos dois números.
        let own = unsafe {
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
            GetDpiForWindow(window)
        };
        if own == 0 || across == 0 {
            return 1.0;
        }
        f64::from(own) / f64::from(across)
    }

    /// O canto da área do jogo na tela, se ela cobrir o monitor inteiro.
    fn covers_monitor(window: HWND) -> Option<POINT> {
        // SAFETY: as estruturas são preenchidas pelo Windows e têm o tamanho informado.
        unsafe {
            let mut client: RECT = std::mem::zeroed();
            let mut corner = POINT { x: 0, y: 0 };
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            if GetClientRect(window, &mut client) == 0
                || ClientToScreen(window, &mut corner) == 0
                || GetMonitorInfoW(monitor, &mut info) == 0
            {
                return None;
            }
            let screen = info.rcMonitor;
            (corner.x <= screen.left
                && corner.y <= screen.top
                && corner.x + client.right >= screen.right
                && corner.y + client.bottom >= screen.bottom)
                .then_some(corner)
        }
    }

    /// Prepara uma imagem do tamanho da área do jogo, deixa `draw` preencher e a lê.
    /// `None` se vier toda preta.
    fn copy(window: HWND, draw: impl Fn(HDC, i32, i32) -> bool) -> Option<Shot> {
        // SAFETY: cada objeto do GDI criado aqui é liberado antes de sair, e o buffer
        // tem exatamente o tamanho que `GetDIBits` preenche (32 bits por ponto).
        let (width, height, pixels) = unsafe {
            let mut client: RECT = std::mem::zeroed();
            if GetClientRect(window, &mut client) == 0 {
                return None;
            }
            let (width, height) = (client.right, client.bottom);
            if width <= 0 || height <= 0 {
                return None;
            }
            let screen = GetDC(std::ptr::null_mut());
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let old = SelectObject(memory, bitmap);
            let drawn = draw(memory, width, height);
            SelectObject(memory, old);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            // Negativo: a primeira linha é a de cima.
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut pixels = vec![0u8; width as usize * height as usize * 4];
            let lines = GetDIBits(
                memory,
                bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(std::ptr::null_mut(), screen);
            if !drawn || lines != height {
                return None;
            }
            (width as u32, height as u32, pixels)
        };
        let rgb: Vec<u8> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[blue, green, red, _]| [red, green, blue])
            .collect();
        (!rgb.iter().all(|&byte| byte < 8)).then_some(Shot { width, height, rgb })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Branca no canto de cima, `lit` por `lit`, e preta no resto.
    fn shot(side: u32, lit: u32) -> Shot {
        let points = (0..side * side).map(|i| i % side < lit && i / side < lit);
        Shot {
            width: side,
            height: side,
            rgb: points
                .flat_map(|on| [if on { 255 } else { 0 }; 3])
                .collect(),
        }
    }

    #[test]
    fn cuts_the_black_left_by_the_windows_scale() {
        let cut = shot(10, 8).trim(96.0 / 120.0);
        assert_eq!((cut.width, cut.height, cut.rgb.len()), (8, 8, 8 * 8 * 3));
        assert!(cut.rgb.iter().all(|&byte| byte == 255));
        // Desenhou na área toda, ou o Windows não tem escala: fica como veio.
        assert_eq!(shot(10, 10).trim(0.8).width, 10);
        assert_eq!(shot(10, 8).trim(1.0).width, 10);
        assert_eq!(shot(10, 8).trim(1.5).width, 10);
    }
}
