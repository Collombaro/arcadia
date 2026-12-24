export type ArtSize = "cover" | "banner" | "hero";

// As lojas guardam as artes em até 2560x1440, e cada uma ocupa memória pelo tamanho
// original. Estes pedidos trazem uma versão perto do tamanho mostrado na tela.
const GOG = { cover: "_glx_vertical_cover", banner: "_ggvgm", hero: "_1600" };
const AMAZON = { cover: "._SX300_", banner: "._SX460_", hero: "._SX1280_" };
const IGDB = { cover: "t_cover_big", banner: "t_screenshot_med", hero: "t_720p" };
const EPIC = { cover: "360", banner: "360", hero: "1280" };

/** Endereço da arte reduzida. Vale o site da imagem: uma loja pode usar a arte de outra. */
export function resized(address: string, size: ArtSize): string {
  let url: URL;
  try {
    url = new URL(address);
  } catch {
    return address;
  }
  switch (url.hostname) {
    case "images.gog.com":
      url.pathname = url.pathname.replace(/^(\/[0-9a-f]+)(\.\w+)$/, `$1${GOG[size]}$2`);
      return url.href;
    case "m.media-amazon.com":
    case "images-na.ssl-images-amazon.com":
      url.pathname = url.pathname.replace(/^(\/images\/I\/[^/.]+)(\.\w+)$/, `$1${AMAZON[size]}$2`);
      return url.href;
    case "cdn1.epicgames.com":
      url.search = `?w=${EPIC[size]}&quality=medium&resize=1`;
      return url.href;
    case "images.igdb.com":
      url.pathname = url.pathname.replace(/\/t_\w+\//, `/${IGDB[size]}/`);
      return url.href;
    default:
      return address;
  }
}

let timer: number | undefined;

/**
 * Começa a baixar a arte grande quando o ponteiro para num jogo, para ela já estar
 * pronta no clique. Só passar por cima não baixa nada.
 */
export function preload(url: string | null) {
  window.clearTimeout(timer);
  if (!url) return;
  timer = window.setTimeout(() => {
    new Image().src = resized(url, "hero");
  }, 120);
}
