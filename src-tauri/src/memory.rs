//! Quanta memória o WebView2 usa.

use tauri::{WebviewWindow, WindowEvent};

/// Argumentos do WebView2, iguais em todas as janelas: as que dividem a pasta de dados
/// não abrem com argumentos diferentes. Os dois primeiros são os padrões do Tauri, que
/// esta lista substitui. Sem o último, a placa de vídeo guarda cada capa que passa pela
/// tela, e rolar uma biblioteca de mil jogos passa de 1 GB.
pub const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
    --autoplay-policy=no-user-gesture-required \
    --disable-gpu-rasterization";

/// Devolve memória enquanto a pessoa usa outro programa, como um jogo. A página
/// continua funcionando e volta ao normal com o foco.
pub fn save_when_unfocused(window: &WebviewWindow) {
    let page = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(focused) = event {
            set_low(&page, !focused);
        }
    });
}

#[cfg(windows)]
fn set_low(window: &WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    use windows_core::Interface;

    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // Um WebView2 antigo não tem esse controle; a Arcádia funciona sem ele.
    let _ = window.with_webview(move |webview| {
        let _ = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|core| core.cast::<ICoreWebView2_19>())
                .and_then(|core| core.SetMemoryUsageTargetLevel(level))
        };
    });
}

#[cfg(not(windows))]
fn set_low(_window: &WebviewWindow, _low: bool) {}
